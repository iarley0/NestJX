import { createHmac, randomBytes, randomUUID } from 'node:crypto'
import { AsyncLocalStorage } from 'node:async_hooks'
import {
  type CanActivate, Controller, type ExecutionContext, ForbiddenException, Get, Inject, Injectable, Module, Req, SetMetadata, UnauthorizedException,
} from '@nestjs/common'
import { APP_GUARD, Reflector } from '@nestjs/core'
import { Edge, type RustRequest } from 'nestjx'

const rolesKey = 'roles'
const publicKey = 'isPublic'
export const Roles = (...roles: string[]) => SetMetadata(rolesKey, roles)
const Public = () => SetMetadata(publicKey, true)
const requestContext = new AsyncLocalStorage<{ requestId: string }>()
export const jwt = {
  algorithm: 'HS256' as const,
  key: process.env.AUTH_SECRET || randomBytes(32).toString('hex'),
  issuer: 'nestjx-example',
  audience: 'authentication',
}

export function signToken(subject: string, roles: string[]) {
  const header = Buffer.from(JSON.stringify({ alg: jwt.algorithm, typ: 'JWT' })).toString('base64url')
  const payload = Buffer.from(JSON.stringify({
    sub: subject, roles, exp: Math.floor(Date.now() / 1000) + 60, iss: jwt.issuer, aud: jwt.audience,
  })).toString('base64url')
  const data = `${header}.${payload}`
  return `${data}.${createHmac('sha256', jwt.key).update(data).digest('base64url')}`
}
export function withRequestContext(request: { headers: Record<string, string | undefined> }, _response: unknown, next: () => void) {
  requestContext.run({ requestId: request.headers['x-request-id'] ?? randomUUID() }, next)
}

@Injectable()
class AuthGuard implements CanActivate {
  constructor(@Inject(Reflector) private readonly reflector: Reflector) {}

  canActivate(context: ExecutionContext) {
    if (this.reflector.getAllAndOverride(publicKey, [context.getHandler(), context.getClass()])) return true
    const user = context.switchToHttp().getRequest<RustRequest>().authClaims
    if (typeof user?.sub !== 'string' || !user.sub || !Array.isArray(user.roles)) throw new UnauthorizedException()
    const roles = user.roles
    const required = this.reflector.getAllAndOverride<string[]>(rolesKey, [context.getHandler(), context.getClass()]) ?? []
    if (required.some((role) => !roles.includes(role))) throw new ForbiddenException()
    return true
  }
}

@Controller()
class AuthController {
  @Edge({ auth: false })
  @Public()
  @Get('health')
  health() { return { status: 'ok' } }

  @Get('profile')
  profile(@Req() request: RustRequest) {
    return { subject: request.authClaims?.sub,
      requestId: requestContext.getStore()?.requestId }
  }

  @Roles('admin')
  @Get('admin')
  admin() { return { secret: 'admin-only' } }
}

@Module({ controllers: [AuthController], providers: [AuthGuard, { provide: APP_GUARD, useExisting: AuthGuard }] })
export class AppModule {}
