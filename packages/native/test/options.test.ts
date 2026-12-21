import { expect, it } from 'vitest'
import { createServer } from '../src/index.js'

it('rejects invalid limits before Node-API numeric conversion', () => {
  for (const options of [
    { maxConnections: 0 },
    { requestTimeoutMs: 1.5 },
    { maxBodyBytes: -1 },
    { maxConcurrentRequests: 2 ** 32 },
  ]) {
    expect(() => createServer(options)).toThrow(RangeError)
  }
  expect(() => createServer({ maxBodyBytes: 0 })).not.toThrow()
})

it('requires a port in range, a handler, and unambiguous routes', async () => {
  const server = createServer()
  await expect(server.listen(65536)).rejects.toThrow('Invalid port')
  await expect(server.listen()).rejects.toThrow('setHandler')
  server.registerRoute({ method: 'GET', path: '/{id}' })
  server.registerRoute({ method: 'get', path: '/{name}' })
  server.setHandler(async () => ({ status: 204 }))
  await expect(server.listen()).rejects.toThrow('invalid route')
})

it('rejects incomplete PEM sources, invalid stream caps and shutdown deadlines', () => {
  for (const tls of [null, {}, { cert: 'cert' }, { cert: { path: '' }, key: 'key' }]) {
    expect(() => createServer({ tls } as never)).toThrow('tls')
  }
  for (const http2 of [null, 'true', [], { maxConcurrentStreams: 0 }, { maxConcurrentStreams: 2 ** 32 }]) {
    expect(() => createServer({ http2 } as never)).toThrow('http2')
  }
  expect(() => createServer({ shutdownTimeoutMs: 0 })).toThrow('shutdownTimeoutMs')
  expect(() => createServer({ streamChannelCapacity: 0 })).toThrow('streamChannelCapacity')
  for (const requestId of [
    null,
    [],
    { unknown: true },
    { header: '' },
    { header: 'Content-Length' },
    { header: 'Host' },
    { trustIncoming: 'yes' },
    { echo: 1 },
  ]) {
    expect(() => createServer({ requestId } as never)).toThrow()
  }
  for (const metrics of [null, [], { extra: true }, { latencyBuckets: 'yes' }]) {
    expect(() => createServer({ metrics } as never)).toThrow('metrics')
  }
})

it('rejects malformed edge settings and missing route dependencies before listening', async () => {
  for (const edge of [
    { jwt: { algorithm: 'none' } },
    { rateLimit: { capacity: 0, refillPerSecond: 1 } },
    { rateLimit: { capacity: 1, refillPerSecond: 0.2 } },
    { cache: { maxBytes: 2 ** 32 } },
    { unknown: true },
  ]) expect(() => createServer({ edge } as never)).toThrow()

  for (const edge of [{ auth: true }, { cacheTtlMs: 100 }]) {
    const server = createServer()
    server.registerRoute({ method: 'GET', path: '/', edge })
    server.setHandler(async () => ({ status: 200 }))
    await expect(server.listen()).rejects.toThrow('requires edge.')
  }
})
