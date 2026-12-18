import { createHmac, randomBytes, randomUUID, timingSafeEqual } from 'node:crypto'
import { AsyncLocalStorage } from 'node:async_hooks'
import {
  type CanActivate, Controller, type ExecutionContext, ForbiddenException, Get, Inject, Injectable, Module, Req, SetMetadata, UnauthorizedException,
} from '@nestjs/common'
import { APP_GUARD, Reflector } from '@nestjs/core'

const rolesKey = 'roles'
const publicKey = 'isPublic'
export const Roles = (...roles: string[]) => SetMetadata(rolesKey, roles)
const Public = () => SetMetadata(publicKey, true)
const requestContext = new AsyncLocalStorage<{ requestId: string }>()
const secret = process.env.AUTH_SECRET || randomBytes(32)

export function signToken(subject: string, roles: string[]) {
  const payload = Buffer.from(JSON.stringify({ subject, roles, expires: Date.now() + 60_000 })).toString('base64url')
  return `${payload}.${createHmac('sha256', secret).update(payload).digest('base64url')}`
}
export function withRequestContext(request: { headers: Record<string, string | undefined> }, _response: unknown, next: () => void) {
  requestContext.run({ requestId: request.headers['x-request-id'] ?? randomUUID() }, next)
}

@Injectable()
class AuthGuard implements CanActivate {
  constructor(@Inject(Reflector) private readonly reflector: Reflector) {}

  canActivate(context: ExecutionContext) {
    if (this.reflector.getAllAndOverride(publicKey, [context.getHandler(), context.getClass()])) return true
    const request = context.switchToHttp().getRequest<{ headers: Record<string, string | undefined>; user?: { subject: string; roles: string[] } }>()
    const [, payload, signature] = /^Bearer ([\w-]+)\.([\w-]{43})$/i.exec(request.headers.authorization ?? '') ?? []
    if (!payload || !signature) throw new UnauthorizedException()
    const expected = createHmac('sha256', secret).update(payload).digest('base64url')
    if (!timingSafeEqual(Buffer.from(signature), Buffer.from(expected))) throw new UnauthorizedException()
    let user: { subject: string; roles: string[]; expires: number }
    try { user = JSON.parse(Buffer.from(payload, 'base64url').toString()) } catch { throw new UnauthorizedException() }
    if (typeof user?.subject !== 'string' || !user.subject || !Array.isArray(user.roles) || !Number.isFinite(user.expires) || user.expires <= Date.now()) throw new UnauthorizedException()
    request.user = user
    const required = this.reflector.getAllAndOverride<string[]>(rolesKey, [context.getHandler(), context.getClass()]) ?? []
    if (required.some((role) => !user.roles.includes(role))) throw new ForbiddenException()
    return true
  }
}

@Controller()
class AuthController {
  @Public()
  @Get('health')
  health() { return { status: 'ok' } }

  @Get('profile')
  profile(@Req() request: { user: { subject: string } }) {
    return { subject: request.user.subject,
      requestId: requestContext.getStore()?.requestId }
  }

  @Roles('admin')
  @Get('admin')
  admin() { return { secret: 'admin-only' } }
}

@Module({ controllers: [AuthController], providers: [AuthGuard, { provide: APP_GUARD, useExisting: AuthGuard }] })
export class AppModule {}
