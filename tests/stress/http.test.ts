import 'reflect-metadata'
import { connect } from 'node:net'
import { Controller, Get, type INestApplication, Module, Post, Res } from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { RustAdapter, type RustResponse } from '@nestjx/platform-rust'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

let entered: PromiseWithResolvers<void>
let release: PromiseWithResolvers<void>
let calls = 0

@Controller()
class Probe {
  @Get()
  ok() {
    calls++
    return 'ok'
  }

  @Post()
  write() {
    calls++
    return 'saved'
  }

  @Get('hold')
  async hold() {
    entered.resolve()
    await release.promise
    return 'late'
  }

  @Get('double')
  double(@Res() res: RustResponse) {
    res.send('first')
    res.send('second')
  }

  @Get('failure')
  async failure() {
    await Promise.resolve()
    throw new Error('sensitive database details')
  }
}

@Module({ controllers: [Probe] })
class App {}

let app: INestApplication
let url: string

beforeEach(async () => {
  vi.stubEnv('NODE_ENV', 'production')
  entered = Promise.withResolvers<void>()
  release = Promise.withResolvers<void>()
  calls = 0
  app = await NestFactory.create(
    App,
    new RustAdapter({
      maxBodySize: 8,
      maxConcurrentRequests: 1,
      requestTimeout: 500,
    }),
    { logger: false, abortOnError: false },
  )
  await app.listen(0, '127.0.0.1')
  url = await app.getUrl()
})

afterEach(async () => {
  release.resolve()
  vi.unstubAllEnvs()
  await app.close()
})

function raw(request: string) {
  return new Promise<string>((resolve, reject) => {
    const socket = connect(Number(new URL(url).port), '127.0.0.1')
    let data = ''
    socket.setTimeout(2500, () => socket.destroy(new Error('socket did not close')))
    socket.on('data', (chunk) => {
      data += chunk
    })
    socket.on('error', reject)
    socket.on('end', () => resolve(data))
    socket.write(request)
  })
}

const post = 'POST / HTTP/1.1\r\nHost: local\r\nConnection: close\r\n'
const get = 'GET / HTTP/1.1\r\nConnection: close\r\n'

it('caps declared and chunked bodies before the controller', async () => {
  expect((await fetch(url, { method: 'POST', body: '123456789' })).status).toBe(413)
  expect(
    await raw(`${post}Transfer-Encoding: chunked\r\n\r\n5\r\n12345\r\n4\r\n6789\r\n0\r\n\r\n`),
  ).toMatch(/^HTTP\/1.1 413 /)
  expect(calls).toBe(0)
  expect((await fetch(url, { method: 'POST', body: '12345678' })).status).toBe(201)
})

it('rejects excessive header counts and oversized header blocks', async () => {
  for (const header of ['X: a\r\n'.repeat(110), `X: ${'a'.repeat(40000)}\r\n`]) {
    try {
      expect(await raw(`${get}Host: local\r\n${header}\r\n`)).toMatch(/^HTTP\/1.1 431 /)
    } catch (error) {
      expect(error).toMatchObject({ code: 'ECONNRESET' })
    }
  }
  expect(calls).toBe(0)
})

it('rejects malformed syntax and conflicting lengths before dispatch', async () => {
  for (const request of [
    'G ET / HTTP/1.1\r\nHost: local\r\n\r\n',
    `${get}Host: local\r\nBad Header: x\r\n\r\n`,
    `${get}Host: local\r\nx: bad\x00value\r\n\r\n`,
    `${post}Content-Length: 1\r\nContent-Length: 2\r\n\r\nab`,
  ]) {
    expect(await raw(request)).toMatch(/^HTTP\/1.1 400 /)
  }
  expect(calls).toBe(0)
})

it('rejects missing, invalid or ambiguous HTTP/1.1 hosts and duplicate credentials or content types', async () => {
  for (const fields of [
    '',
    'Host: bad host\r\n',
    'Host: local:99999\r\n',
    'Host: user@local\r\n',
    'Host: local,other\r\n',
    'Host: local\r\nHost: other\r\n',
    'Host: local\r\nAuthorization: a\r\nAuthorization: b\r\n',
    'Host: local\r\nContent-Type: text/plain\r\nContent-Type: application/json\r\n',
  ]) {
    expect(await raw(`${get}${fields}\r\n`)).toMatch(/^HTTP\/1.1 400 /)
  }
  expect(
    await raw('GET http://other/ HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n'),
  ).toMatch(/^HTTP\/1.1 400 /)
  expect(calls).toBe(0)
})

it('closes an incomplete request head before dispatch', async () => {
  expect(await raw('GET / HTTP/1.1\r\nHost:')).toBe('')
  expect(calls).toBe(0)
})

it('times out partial bodies and holds JS capacity until a late controller settles', async () => {
  expect(await raw(`${post}Content-Length: 4\r\n\r\na`)).toMatch(/^HTTP\/1.1 504 /)
  expect((await fetch(`${url}/hold`)).status).toBe(504)
  expect((await fetch(url)).status).toBe(503)
  release.resolve()
  await vi.waitFor(async () => expect(await (await fetch(url)).text()).toBe('ok'))
})

it('sheds a burst at capacity and recovers after a client disconnect', async () => {
  const client = new AbortController()
  const pending = fetch(`${url}/hold`, { signal: client.signal })
  await entered.promise
  const statuses = await Promise.all(
    Array.from({ length: 24 }, async () => (await fetch(url)).status),
  )
  expect(statuses).toEqual(Array(24).fill(503))
  expect(calls).toBe(0)
  client.abort()
  await expect(pending).rejects.toMatchObject({ name: 'AbortError' })
  release.resolve()
  await vi.waitFor(async () => expect((await fetch(url)).status).toBe(200))
})

it('commits once and hides async failures and stack traces in production', async () => {
  const double = await raw('GET /double HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n')
  expect(double.match(/HTTP\/1.1/g)).toHaveLength(1)
  expect(double).toMatch(/^HTTP\/1.1 200 /)
  expect(double.split('\r\n\r\n')[1]).toBe('first')
  const failure = await fetch(`${url}/failure`)
  expect(failure.status).toBe(500)
  expect(await failure.json()).toEqual({ statusCode: 500, message: 'Internal server error' })
  expect((await fetch(url)).status).toBe(200)
})
