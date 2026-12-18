import 'reflect-metadata'
import {
  type ArgumentsHost,
  Body,
  Catch,
  Controller,
  Delete,
  type ExecutionContext,
  Get,
  Head,
  Header,
  Headers,
  HttpCode,
  HttpException,
  type INestApplication,
  Module,
  Options,
  Param,
  ParseIntPipe,
  Patch,
  Post,
  Put,
  Query,
  Redirect,
  Res,
  UseFilters,
  UseGuards,
  UseInterceptors,
} from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { AppModule } from '@nestjx/hello-world'
import { RustAdapter, type RustAdapterOptions, type RustResponse } from '@nestjx/platform-rust'
import { map } from 'rxjs'
import { afterEach, expect, it } from 'vitest'

const entered = Promise.withResolvers<void>()
const release = Promise.withResolvers<void>()
const slow = Promise.withResolvers<void>()

@Catch(HttpException)
class TestFilter {
  catch(error: HttpException, host: ArgumentsHost) {
    host.switchToHttp().getResponse<RustResponse>().status(error.getStatus()).send('filtered')
  }
}

@Controller('test')
class TestController {
  @Put(':id')
  replace(@Param('id') id: string, @Query('tag') tags: string[], @Body() body: unknown) {
    return { id, tags, body }
  }

  @Patch(':id')
  patch(@Body() text: string, @Headers('x-tag') tag: string) {
    return `${tag}: ${text}`
  }

  @Delete(':id')
  @HttpCode(204)
  remove() {
    return 'discard'
  }

  @Post('bytes')
  echo(@Body() body: Buffer) {
    return body
  }

  @Options()
  @Header('Allow', 'GET, HEAD, OPTIONS')
  options() {}

  @Head()
  @Header('X-Head', 'explicit')
  head() {
    return 'discard'
  }

  @Get()
  @Redirect('/api/hello/Ana', 307)
  redirect() {}

  @Get('item/:id')
  item(@Param('id') id: string) {
    return id
  }

  @Head('item/:name')
  itemHead(@Param('name') name: string, @Res() res: RustResponse) {
    res.setHeader('x-name', name).end()
  }

  @Get('cookies')
  cookies(@Res({ passthrough: true }) res: RustResponse) {
    res.setHeader('Set-Cookie', 'a=1; HttpOnly')
    res.appendHeader('set-cookie', 'b=2; Path=/')
    return 'ok'
  }

  @Get('protected/:id')
  @UseGuards({
    canActivate: (ctx: ExecutionContext) =>
      ctx.switchToHttp().getRequest().headers.authorization === 'allowed',
  })
  @UseInterceptors({ intercept: (_ctx, next) => next.handle().pipe(map((id) => ({ id }))) })
  @UseFilters(TestFilter)
  protected(@Param('id', ParseIntPipe) id: number) {
    return id
  }

  @Get('failure')
  failure() {
    throw new Error('private details')
  }

  @Get('slow')
  async timeout() {
    await slow.promise
    return 'late'
  }

  @Get('drain')
  async drain() {
    entered.resolve()
    await release.promise
    return 'drained'
  }
}

@Module({ imports: [AppModule], controllers: [TestController] })
class TestModule {}

let app: INestApplication

async function start(options?: RustAdapterOptions) {
  app = await NestFactory.create(TestModule, new RustAdapter(options), {
    logger: false,
    abortOnError: false,
  })
  app.setGlobalPrefix('api')
  await app.listen(0, '127.0.0.1')
  return await app.getUrl()
}

afterEach(async () => {
  await app?.close()
})

it('runs the compiled hello-world module through DI and uses Nest status, headers and exceptions', async () => {
  const url = await start()
  const hello = await fetch(`${url}/api/hello/Jos%C3%A9%20Silva?lang=pt`)
  expect(hello.status).toBe(200)
  expect(await hello.json()).toEqual({ message: 'Olá, José Silva!' })
  const post = (body: string) =>
    fetch(`${url}/api/hello`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body,
    })
  const accepted = await post('{"name":"Ana"}')
  expect(accepted.status).toBe(202)
  expect(accepted.headers.get('x-greeting')).toBe('accepted')
  expect(await accepted.json()).toEqual({ message: 'Hello, Ana!' })
  const invalid = await post('{}')
  expect(invalid.status).toBe(400)
  expect(await invalid.json()).toMatchObject({ message: 'A name is required' })
  expect((await post('{')).status).toBe(400)
  expect((await fetch(`${url}/api/hello/%FF`)).status).toBe(400)
})

it('supports PUT, PATCH, DELETE and preserves repeated query values, text and arbitrary bytes', async () => {
  const url = await start()
  const item = `${url}/api/test/a%2Fb`
  const put = await fetch(`${item}?tag=a+b&tag=c%2Fd`, {
    method: 'PUT',
    headers: { 'content-type': 'application/json' },
    body: '{"ok":true}',
  })
  expect(await put.json()).toEqual({ id: 'a/b', tags: ['a b', 'c/d'], body: { ok: true } })
  const patch = await fetch(item, { method: 'PATCH', headers: { 'x-tag': 'test' }, body: 'Olá' })
  expect(await patch.text()).toBe('test: Olá')
  const deleted = await fetch(item, { method: 'DELETE' })
  expect(deleted.status).toBe(204)
  expect(await deleted.text()).toBe('')
  const bytes = Buffer.from([0, 255, 128, 13, 10])
  const echo = await fetch(`${url}/api/test/bytes`, {
    method: 'POST',
    headers: { 'content-type': 'application/octet-stream' },
    body: bytes,
  })
  expect(echo.status).toBe(201)
  expect(echo.headers.get('content-type')).toBe('application/octet-stream')
  expect(Buffer.from(await echo.arrayBuffer())).toEqual(bytes)
})

it('handles explicit OPTIONS and HEAD, implicit HEAD, redirects and separate cookies', async () => {
  const url = await start()
  const path = `${url}/api/test`
  const options = await fetch(path, { method: 'OPTIONS' })
  expect(options.headers.get('allow')).toBe('GET, HEAD, OPTIONS')
  const head = await fetch(path, { method: 'HEAD' })
  expect(head.headers.get('x-head')).toBe('explicit')
  expect(await head.text()).toBe('')
  const explicit = await fetch(`${path}/item/abc`, { method: 'HEAD' })
  expect(explicit.headers.get('x-name')).toBe('abc')
  const implicit = await fetch(`${url}/api/hello/Ana`, { method: 'HEAD' })
  expect(implicit.status).toBe(200)
  expect(implicit.headers.get('content-type')).toContain('application/json')
  expect(await implicit.text()).toBe('')
  const redirect = await fetch(path, { redirect: 'manual' })
  expect(redirect.status).toBe(307)
  expect(redirect.headers.get('location')).toBe('/api/hello/Ana')
  const cookies = await fetch(`${path}/cookies`)
  expect(cookies.headers.getSetCookie()).toEqual(['a=1; HttpOnly', 'b=2; Path=/'])
})

it('uses Nest guards, pipes, interceptors and filters on native routes', async () => {
  const url = await start()
  const path = `${url}/api/test/protected`
  const denied = await fetch(`${path}/42`)
  expect(denied.status).toBe(403)
  expect(await denied.text()).toBe('filtered')
  expect((await fetch(`${path}/42`, { method: 'HEAD' })).status).toBe(403)
  const headers = { authorization: 'allowed' }
  expect((await fetch(`${path}/bad`, { headers })).status).toBe(400)
  expect(await (await fetch(`${path}/42`, { headers })).json()).toEqual({ id: 42 })
})

it('uses Nest 404s inside and outside the prefix and hides unexpected errors', async () => {
  const url = await start()
  for (const path of ['/hello/Ana', '/api/absent?q=a']) {
    const res = await fetch(url + path)
    expect(res.status).toBe(404)
    expect(await res.json()).toMatchObject({ statusCode: 404, message: `Cannot GET ${path}` })
  }
  const failure = await fetch(`${url}/api/test/failure`)
  expect(failure.status).toBe(500)
  expect(await failure.json()).toEqual({ statusCode: 500, message: 'Internal server error' })
})

it('isolates concurrent requests', async () => {
  const url = await start()
  const ids = await Promise.all(
    Array.from({ length: 32 }, async (_, i) => {
      const res = await fetch(`${url}/api/hello/${i}`)
      expect(await res.json()).toEqual({ message: `Hello, ${i}!` })
      return res.headers.get('x-request-id')
    }),
  )
  expect(new Set(ids).size).toBe(32)
})

it('enforces native byte limits and timeouts and discards late results', async () => {
  const url = await start({ maxBodySize: 3, requestTimeout: 200 })
  const post = (body: string) => fetch(`${url}/api/test/bytes`, { method: 'POST', body })
  expect((await post('123')).status).toBe(201)
  expect((await post('1234')).status).toBe(413)
  try {
    expect((await fetch(`${url}/api/test/slow`)).status).toBe(504)
  } finally {
    slow.resolve()
  }
  expect(await (await post('abc')).text()).toBe('abc')
})

it('drains a running handler and closes the listener on app.close()', async () => {
  const url = await start()
  const pending = fetch(`${url}/api/test/drain`)
  await entered.promise
  const closing = app.close()
  release.resolve()
  expect(await (await pending).text()).toBe('drained')
  await closing
  expect(app.getHttpServer().address()).toBeNull()
  await expect(fetch(url)).rejects.toThrow()
})

it('rejects a failed native bind and can retry on a free port', async () => {
  const url = await start()
  const second = await NestFactory.create(AppModule, new RustAdapter(), {
    logger: false,
    abortOnError: false,
  })
  try {
    await expect(second.listen(Number(new URL(url).port))).rejects.toThrow('HTTP listener')
    await second.listen(0)
    const response = await fetch(await second.getUrl())
    expect(await response.json()).toEqual({ message: 'Hello, world!' })
  } finally {
    await second.close()
  }
})
