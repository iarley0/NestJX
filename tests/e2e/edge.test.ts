import 'reflect-metadata'
import { createHmac, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { Controller, Get, Header, Module, Req, type INestApplication } from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { Edge, RustAdapter, type EdgeOptions, type RustRequest } from 'nestjx'
import { afterEach, expect, it } from 'vitest'

let calls = 0
let dispatched = 0

@Controller()
class Routes {
  @Get('private')
  @Edge({ auth: true })
  privateRoute(@Req() request: RustRequest) {
    calls++
    return request.authClaims
  }

  @Get('limited/:id')
  @Edge({ auth: false, rateLimit: { capacity: 1, refillPerSecond: 1 } })
  limited() { return ++calls }

  @Get('public')
  @Edge({ auth: false, cacheTtlMs: 60000 })
  publicRoute(@Req() request: RustRequest) {
    return { calls: ++calls, claims: request.headers['x-nestjx-auth-claims'] }
  }

  @Get('short')
  @Edge({ auth: false, cacheTtlMs: 10 })
  short() { return ++calls }

  @Get('cookie')
  @Header('Set-Cookie', 'user=private')
  @Edge({ auth: false, cacheTtlMs: 60000 })
  cookie() { return ++calls }
}

@Module({ controllers: [Routes] })
class App {}

let app: INestApplication | undefined
const key = randomBytes(32).toString('hex')
const jwt = { algorithm: 'HS256' as const, key, issuer: 'test', audience: 'api' }
const claims = { iss: 'test', aud: 'api', sub: 'José', exp: Math.floor(Date.now() / 1000) + 120 }
const encode = (data: object) => Buffer.from(JSON.stringify(data)).toString('base64url')

async function start(edge: EdgeOptions = {}) {
  calls = dispatched = 0
  const adapter = new RustAdapter({ edge: { jwt, cache: { maxBytes: 16384 }, ...edge } })
  app = await NestFactory.create(App, adapter, { logger: false, abortOnError: false })
  app.use((_req: unknown, _res: unknown, next: () => void) => { dispatched++; next() })
  await app.listen(0, '127.0.0.1')
  const base = await app.getUrl()
  return { adapter, get: (path: string, headers: Record<string, string> = {}, method = 'GET') =>
    fetch(base + path, { headers, method }) }
}

afterEach(async () => { await app?.close() })

it('rejects bad JWTs before JS and replaces untrusted claims on successful dispatch', async () => {
  const { adapter, get } = await start()
  const bearer = (extra: object) => {
    const data = `${encode({ alg: 'HS256' })}.${encode({ ...claims, ...extra })}`
    return `Bearer ${data}.${createHmac('sha256', key).update(data).digest('base64url')}`
  }
  const forged = { 'x-nestjx-auth-claims': encode({ sub: 'admin' }) }
  for (const authorization of ['', 'Bearer invalid', bearer({ exp: 1 }), bearer({ nbf: claims.exp }),
    bearer({ iss: 'other' }), bearer({ aud: 'other' })]) {
    expect((await get('/private', { authorization, ...forged })).status).toBe(401)
  }
  expect(dispatched).toBe(0)
  expect(calls).toBe(0)
  const valid = await get('/private', { authorization: bearer({}), ...forged })
  expect(await valid.json()).toEqual(claims)
  expect(calls).toBe(1)
  expect(adapter.getPrometheusMetrics()).toContain('nestjx_edge_short_circuit_total{layer="jwt"} 6')
})

it.each(['RS256', 'EdDSA'] as const)('verifies %s against a public PEM and rejects an algorithm mismatch', async algorithm => {
  const { privateKey, publicKey } = algorithm === 'RS256'
    ? generateKeyPairSync('rsa', { modulusLength: 2048 })
    : generateKeyPairSync('ed25519')
  const pem = publicKey.export({ format: 'pem', type: 'spki' }).toString()
  const { get } = await start({ jwt: { ...jwt, algorithm, key: pem } })
  const data = `${encode({ alg: algorithm })}.${encode(claims)}`
  const signature = sign(algorithm === 'RS256' ? 'sha256' : null, Buffer.from(data), privateKey)
  const authorization = `Bearer ${data}.${signature.toString('base64url')}`
  expect(await (await get('/private', { authorization })).json()).toEqual(claims)
  const wrong = `${encode({ alg: 'HS256' })}.${encode(claims)}`
  const mismatch = `Bearer ${wrong}.${createHmac('sha256', key).update(wrong).digest('base64url')}`
  expect((await get('/private', { authorization: mismatch })).status).toBe(401)
  expect(dispatched).toBe(1)
  expect(calls).toBe(1)
})

it('shares a route bucket across params and rejects a burst without dispatching again', async () => {
  const { get, adapter } = await start()
  const first = await get('/limited/a')
  expect(first.status).toBe(200)
  expect(first.headers.get('x-ratelimit-remaining')).toBe('0')
  const second = await get('/limited/b')
  expect(second.status).toBe(429)
  expect(second.headers.get('retry-after')).toBe('1')
  expect(dispatched).toBe(1)
  expect(calls).toBe(1)
  expect(adapter.getMetrics().edgeShortCircuits?.rate_limit).toBe(1)
})

it('rate limits before JWT and cache hits with a shared global bucket', async () => {
  const { get } = await start({ rateLimit: { capacity: 3, refillPerSecond: 1 } })
  expect((await get('/private')).status).toBe(401)
  expect((await get('/public')).headers.get('x-ratelimit-remaining')).toBe('1')
  const hit = await get('/public')
  expect(hit.headers.get('x-nestjx-cache')).toBe('HIT')
  expect(hit.headers.get('x-ratelimit-remaining')).toBe('0')
  expect((await get('/public')).status).toBe(429)
  expect(dispatched).toBe(1)
  expect(calls).toBe(1)
})

it('serves public hits without JS and isolates methods, query, encoding and cookies', async () => {
  const { get, adapter } = await start()
  const first = await get('/public?q=1', { 'x-nestjx-auth-claims': 'forged', 'x-request-id': 'first' })
  expect(first.headers.get('x-nestjx-cache')).toBe('MISS')
  expect(await first.json()).toEqual({ calls: 1 })
  const hit = await get('/public?q=1', { 'x-request-id': 'second' })
  expect(hit.headers.get('x-nestjx-cache')).toBe('HIT')
  expect(hit.headers.get('x-request-id')).toBe('second')
  expect(await hit.json()).toEqual({ calls: 1 })
  expect(calls).toBe(1)
  expect(dispatched).toBe(1)
  expect(adapter.getMetrics().edgeShortCircuits?.cache).toBe(1)
  expect((await get('/public?q=2')).headers.get('x-nestjx-cache')).toBe('MISS')
  expect((await get('/public?q=1', { 'accept-encoding': 'identity' })).headers.get('x-nestjx-cache')).toBe('MISS')
  expect((await get('/public?q=1', {}, 'HEAD')).headers.get('x-nestjx-cache')).toBe('MISS')
  expect((await get('/public?q=1', {}, 'HEAD')).headers.get('x-nestjx-cache')).toBe('HIT')
  expect((await get('/public?q=1', { cookie: 'session=private' })).headers.get('x-nestjx-cache')).toBeNull()
  for (let i = 0; i < 2; i++) expect((await get('/cookie')).headers.get('x-nestjx-cache')).toBeNull()
  expect(calls).toBe(7)
})


it('expires public entries and bypasses authorization even on a public route', async () => {
  const { get } = await start()
  expect((await get('/short')).headers.get('x-nestjx-cache')).toBe('MISS')
  await new Promise(resolve => setTimeout(resolve, 30))
  expect((await get('/short')).headers.get('x-nestjx-cache')).toBe('MISS')
  expect((await get('/short', { authorization: 'Bearer private' })).headers.get('x-nestjx-cache')).toBeNull()
  expect(calls).toBe(3)
})
