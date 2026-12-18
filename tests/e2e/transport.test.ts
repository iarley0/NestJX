import 'reflect-metadata'
import { execFileSync } from 'node:child_process'
import { once } from 'node:events'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { type ClientHttp2Session, connect } from 'node:http2'
import { request } from 'node:https'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { text } from 'node:stream/consumers'
import {
  Body,
  Controller,
  Get,
  Headers,
  HttpException,
  Module,
  Param,
  Post,
  Query,
  Res,
  UseGuards,
  ValidationPipe,
} from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { RustAdapter, type RustResponse } from '@nestjx/platform-rust'
import { IsString } from 'class-validator'
import { expect, it } from 'vitest'

const pem = execFileSync(
  'cargo',
  ['run', '--quiet', '--locked', '-p', 'nestjx-http', '--example', 'test_certificate'],
  { encoding: 'utf8' },
)
const split = pem.indexOf('-----BEGIN PRIVATE KEY-----')
const cert = pem.slice(0, split)
const key = Buffer.from(pem.slice(split))

class Message {
  @IsString()
  message!: string
}

@Controller()
class Transport {
  @Get('items/:id')
  item(
    @Param('id') id: string,
    @Query('q') q: string[],
    @Headers('host') host: string,
    @Headers('x-tag') tag: string,
    @Res({ passthrough: true }) res: RustResponse,
  ) {
    res.setHeader('Set-Cookie', ['a=1', 'b=2'])
    return { id, q, host, tag }
  }

  @Post('echo')
  @UseGuards({
    canActivate: (ctx) => ctx.switchToHttp().getRequest().headers.authorization === 'allowed',
  })
  echo(@Body(new ValidationPipe({ expectedType: Message, whitelist: true })) body: Message) {
    return body
  }

  @Get('error')
  error() {
    throw new HttpException('expected', 409)
  }

  readonly entered = Promise.withResolvers<void>()
  readonly release = Promise.withResolvers<string>()

  @Get('drain')
  drain() {
    this.entered.resolve()
    return this.release.promise
  }
}

@Module({ controllers: [Transport] })
class App {}

function send(
  url: string,
  session: ClientHttp2Session | undefined,
  path: string,
  body?: string,
  allowed = true,
) {
  const method = body ? 'POST' : 'GET'
  const headers = {
    'content-type': 'application/json',
    authorization: allowed ? 'allowed' : 'blocked',
    'x-tag': ['a', 'b'],
  }
  return new Promise<{ status: number | undefined; cookies: string[] | undefined; body: string }>(
    (resolve, reject) => {
      if (session) {
        const stream = session.request({
          ':path': path,
          ':method': method,
          ':authority': new URL(url).host,
          ...headers,
        })
        stream.on('error', reject)
        stream.on('response', (fields) => {
          text(stream).then(
            (body) => resolve({ status: fields[':status'], cookies: fields['set-cookie'], body }),
            reject,
          )
        })
        stream.end(body)
      } else {
        const req = request(url + path, { method, headers, ca: cert }, (res) => {
          text(res).then(
            (body) => resolve({ status: res.statusCode, cookies: res.headers['set-cookie'], body }),
            reject,
          )
        })
        req.on('error', reject)
        req.end(body)
      }
    },
  )
}

it.each(['https', 'h2', 'h2c'])(
  'runs the Nest lifecycle and drains requests over %s',
  async (protocol) => {
    const dir = mkdtempSync(join(tmpdir(), 'nestjx-tls-'))
    const path = join(dir, 'key.pem')
    writeFileSync(path, key, { mode: 0o600 })
    const adapter = new RustAdapter({
      ...(protocol === 'https'
        ? { tls: { cert, key: { path } } }
        : protocol === 'h2'
          ? { tls: { cert: Buffer.from(cert), key } }
          : {}),
      http2: protocol === 'h2c' ? true : { maxConcurrentStreams: 4 },
      shutdownTimeout: 2000,
    })
    const app = await NestFactory.create(App, adapter, { logger: false, abortOnError: false })
    const controller = app.get(Transport)
    let session: ClientHttp2Session | undefined
    try {
      await app.listen(0, '127.0.0.1')
      const url = await app.getUrl()
      expect(new URL(url).protocol).toBe(protocol === 'h2c' ? 'http:' : 'https:')
      if (protocol !== 'https') {
        session = connect(url, { ca: cert, servername: 'localhost' })
        await once(session, 'remoteSettings')
        expect(session.remoteSettings.maxConcurrentStreams).toBe(protocol === 'h2c' ? 100 : 4)
        if (protocol === 'h2') expect(session.alpnProtocol).toBe('h2')
      }
      if (protocol === 'h2c') {
        const http1 = await fetch(`${url}/error`)
        expect(http1.status).toBe(409)
        await http1.text()
      }
      const item = await send(url, session, '/items/a%2Fb?q=1&q=2')
      expect(item.status).toBe(200)
      expect(item.cookies).toEqual(['a=1', 'b=2'])
      expect(JSON.parse(item.body)).toEqual({
        id: 'a/b',
        q: ['1', '2'],
        host: new URL(url).host,
        tag: 'a, b',
      })
      expect((await send(url, session, '/echo', '{}', false)).status).toBe(403)
      expect((await send(url, session, '/echo', '{"message":42}')).status).toBe(400)
      expect(await send(url, session, '/echo', '{"message":"ok","extra":42}')).toMatchObject({
        status: 201,
        body: '{"message":"ok"}',
      })
      expect((await send(url, session, '/error')).status).toBe(409)
      const pending = send(url, session, '/drain')
      await controller.entered.promise
      const goaway = session && once(session, 'goaway')
      const closing = app.close()
      if (goaway) expect((await goaway)[0]).toBe(0)
      controller.release.resolve('done')
      expect(await pending).toMatchObject({ status: 200, body: 'done' })
      await closing
      expect(adapter.getHttpServer().address()).toBeNull()
    } finally {
      controller.release.resolve('done')
      session?.destroy()
      if (adapter.metrics()) await app.close()
      rmSync(dir, { recursive: true, force: true })
    }
  },
)

it('refuses missing files and invalid PEM without starting a cleartext listener', async () => {
  for (const tls of [
    { cert: { path: join(tmpdir(), 'nestjx-missing-cert.pem') }, key },
    { cert, key: 'invalid' },
    { cert: 'invalid', key },
  ]) {
    const adapter = new RustAdapter({ tls })
    await expect(adapter.listen(0)).rejects.toThrow(/tls\.(cert|key)/)
    expect(adapter.getHttpServer().address()).toBeNull()
  }
})
