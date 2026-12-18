import 'reflect-metadata'
import { AsyncLocalStorage } from 'node:async_hooks'
import { randomBytes } from 'node:crypto'
import { setImmediate } from 'node:timers/promises'
import {
  type ArgumentsHost,
  BadRequestException,
  Body,
  Catch,
  Controller,
  Cookies,
  type ExecutionContext,
  Get,
  HttpException,
  type INestApplication,
  Inject,
  Injectable,
  type MiddlewareConsumer,
  Module,
  Param,
  ParseIntPipe,
  Post,
  RequestMethod,
  Res,
  Scope,
  SetMetadata,
  SignedCookies,
  UseFilters,
  UseGuards,
  UseInterceptors,
  ValidationPipe,
  VersioningType,
} from '@nestjs/common'
import { HttpAdapterHost, NestFactory, Reflector, REQUEST } from '@nestjs/core'
import { RustAdapter, type RustRequest, type RustResponse } from '@nestjx/platform-rust'
import { Type } from 'class-transformer'
import { IsInt, Min } from 'class-validator'
import { map, of } from 'rxjs'
import { afterAll, beforeAll, expect, it } from 'vitest'

const context = new AsyncLocalStorage<string>()
const shutdown: string[] = []
let writes = 0
let instances = 0

class Order {
  @Type(() => Number)
  @IsInt()
  @Min(1)
  count!: number
}

@Injectable({ scope: Scope.REQUEST })
class Trace {
  readonly instance = ++instances
  constructor(@Inject(REQUEST) readonly request: RustRequest) {}
}

@Injectable()
class RoleGuard {
  constructor(@Inject(Reflector) private readonly reflector: Reflector) {}
  canActivate(ctx: ExecutionContext) {
    const role = this.reflector.get<string>('role', ctx.getHandler())
    return (
      ctx.getType() === 'http' &&
      ctx.getClass() === Orders &&
      role === 'writer' &&
      ctx.switchToHttp().getRequest().headers.authorization === role
    )
  }
}

@Catch(HttpException)
class Rejection {
  catch(error: HttpException, host: ArgumentsHost) {
    host.switchToHttp().getResponse<RustResponse>().status(error.getStatus()).send('rejected')
  }
}

@Controller({ path: 'orders', version: '1' })
class Orders {
  constructor(
    @Inject(Trace) private readonly trace: Trace,
    @Inject(HttpAdapterHost) private readonly host: HttpAdapterHost,
  ) {}

  @Post(':id')
  @SetMetadata('role', 'writer')
  @UseGuards(RoleGuard)
  @UseFilters(Rejection)
  @UseInterceptors({ intercept: (_, next) => next.handle().pipe(map((order) => ({ order }))) })
  create(
    @Param('id', ParseIntPipe) id: number,
    @Body(
      new ValidationPipe({
        expectedType: Order,
        transform: true,
        whitelist: true,
        forbidNonWhitelisted: true,
      }),
    )
    dto: Order,
  ) {
    writes++
    return of({ id, count: dto.count, transformed: dto instanceof Order })
  }

  @Get('trace')
  async read() {
    await setImmediate()
    return {
      instance: this.trace.instance,
      header: this.trace.request.headers['x-trace'],
      store: context.getStore(),
    }
  }

  @Get('cookies')
  cookies(
    @Cookies('theme') theme: string,
    @SignedCookies('sid') sid: string,
    @Res({ passthrough: true }) res: RustResponse,
  ) {
    this.host.httpAdapter.setCookie(res, 'sid', 'verified', { signed: true, httpOnly: true })
    this.host.httpAdapter.clearCookie(res, 'old')
    return { theme, sid }
  }
}

@Injectable()
class Mark {
  use(_req: RustRequest, res: RustResponse, next: () => void) {
    res.setHeader('x-matched', 'yes')
    next()
  }
}

@Module({ controllers: [Orders], providers: [Trace, RoleGuard] })
class App {
  configure(consumer: MiddlewareConsumer) {
    consumer.apply(Mark).forRoutes({ path: 'orders/:id', method: RequestMethod.POST, version: '1' })
  }
  onModuleDestroy() {
    shutdown.push('destroy')
  }
  beforeApplicationShutdown() {
    shutdown.push('before')
  }
  onApplicationShutdown() {
    shutdown.push('after')
  }
}

let app: INestApplication
let origin: string
let url: string
const client = 'https://client.example'

beforeAll(async () => {
  app = await NestFactory.create(App, new RustAdapter(), {
    abortOnError: false,
    logger: false,
    cookies: { secret: randomBytes(32).toString('hex') },
  })
  app.setGlobalPrefix('api')
  app.enableVersioning({ type: VersioningType.URI })
  app.enableCors({ origin: [client], credentials: true })
  app.use((req: RustRequest, res: RustResponse, next: (error?: Error) => void) => {
    if (req.headers.stop) return res.status(401).end()
    if (req.headers.fail) return next(new BadRequestException())
    context.run(req.headers['x-trace'] ?? '', next)
  })
  app.use('/api/v1/orders', async (req: RustRequest, res: RustResponse, next: () => void) => {
    await setImmediate()
    if (req.headers.reject) throw new BadRequestException()
    res.setHeader('x-mounted', 'yes')
    next()
    if (req.headers.repeat) next()
  })
  await app.listen(0, '127.0.0.1')
  origin = await app.getUrl()
  url = `${origin}/api/v1/orders`
})

afterAll(async () => {
  await app.close()
  expect(shutdown).toEqual(['destroy', 'before', 'after'])
  expect(app.getHttpServer().address()).toBeNull()
})

it('enforces metadata guards before DTO and parameter pipes, including on invalid inputs', async () => {
  const post = (body: unknown, authorization = 'writer', id = '42') =>
    fetch(`${url}/${id}`, {
      method: 'POST',
      headers: { authorization, 'content-type': 'application/json', repeat: '1' },
      body: JSON.stringify(body),
    })
  for (const [response, status] of [
    [await post({ count: 1 }, ''), 403],
    [await post({}, 'reader'), 403],
    [await post({ count: 'bad' }), 400],
    [await post({ count: 0 }), 400],
    [await post({ count: 1, admin: true }), 400],
    [await post({ count: 1 }, 'writer', 'bad'), 400],
  ] as const) {
    expect(response.headers.get('x-matched')).toBe('yes')
    expect(response.status).toBe(status)
    expect(await response.text()).toBe('rejected')
  }
  expect(writes).toBe(0)
  const response = await post({ count: '2' })
  expect(response.headers.get('x-mounted')).toBe('yes')
  expect(response.status).toBe(201)
  expect(await response.json()).toEqual({ order: { id: 42, count: 2, transformed: true } })
  expect(writes).toBe(1)
})

it('isolates request-scoped injection and AsyncLocalStorage through concurrent awaits', async () => {
  const ids = await Promise.all(
    Array.from({ length: 24 }, async (_, i) => {
      const response = await fetch(`${url}/trace`, { headers: { 'x-trace': String(i) } })
      expect(response.headers.has('x-matched')).toBe(false)
      const trace = await response.json()
      expect(trace).toMatchObject({ header: String(i), store: String(i) })
      return trace.instance
    }),
  )
  expect(new Set(ids).size).toBe(ids.length)
})

it('requires the prefix and URI version and permits middleware to stop or fail', async () => {
  for (const path of ['/v1/orders/trace', '/api/orders/trace', '/api/v2/orders/trace']) {
    expect((await fetch(origin + path)).status).toBe(404)
  }
  const outside = await fetch(`${url}-other/trace`)
  expect(outside.headers.has('x-mounted')).toBe(false)
  expect((await fetch(`${url}/trace`, { headers: { reject: '1' } })).status).toBe(400)
  expect((await fetch(`${url}/trace`, { headers: { stop: '1' } })).status).toBe(401)
  expect((await fetch(`${url}/trace`, { headers: { fail: '1' } })).status).toBe(400)
})

it('handles preflight and withholds cross-origin access for unlisted origins', async () => {
  const preflight = await fetch(`${url}/42`, {
    method: 'OPTIONS',
    headers: {
      origin: client,
      'access-control-request-method': 'POST',
      'access-control-request-headers': 'authorization',
    },
  })
  expect(preflight.status).toBe(204)
  expect(preflight.headers.get('access-control-allow-origin')).toBe(client)
  expect(preflight.headers.get('access-control-allow-credentials')).toBe('true')
  expect(preflight.headers.get('access-control-allow-headers')).toBe('authorization')
  const denied = await fetch(`${url}/trace`, { headers: { origin: 'https://other.example' } })
  expect(denied.headers.has('access-control-allow-origin')).toBe(false)
  expect(denied.headers.get('vary')).toContain('Origin')
})

it('reads encoded cookies, verifies signatures and clears a separate cookie', async () => {
  const read = (cookie: string) => fetch(`${url}/cookies`, { headers: { cookie } })
  const first = await read('theme=dark%20blue; sid=forged')
  expect(await first.json()).toEqual({ theme: 'dark blue' })
  const cookies = first.headers.getSetCookie()
  expect(cookies).toHaveLength(2)
  expect(cookies[0]).toContain('HttpOnly')
  expect(cookies[1]).toMatch(/^old=.*Expires=/i)
  const signed = cookies[0]?.split(';')[0] ?? ''
  expect(await (await read(signed)).json()).toEqual({ sid: 'verified' })
  expect(await (await read(`${signed}x`)).json()).toEqual({})
})
