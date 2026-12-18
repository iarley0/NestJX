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
