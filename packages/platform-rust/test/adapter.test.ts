import { StreamableFile } from '@nestjs/common'
import { PassThrough } from 'node:stream'
import { SSE_METADATA } from '@nestjs/common/internal'
import { AbstractHttpAdapter } from '@nestjs/core'
import { expect, it } from 'vitest'
import { RustAdapter, RustRequest, RustResponse } from '../src/index.js'

it('implements the Nest adapter and exposes only the native listen contract', async () => {
  const adapter = new RustAdapter()
  expect(adapter).toBeInstanceOf(AbstractHttpAdapter)
  expect(adapter.getType()).toBe('rust')
  adapter.initHttpServer({})
  const server = adapter.getHttpServer()
  expect(server.address()).toBeNull()
  expect(() => Reflect.get(server, 'setTimeout')).toThrow('net.Server.setTimeout')
  expect(() => server.once('request', () => {})).toThrow('server event')
  await expect(adapter.listen('/tmp/socket')).rejects.toThrow('TCP port')
  expect(() => new RustAdapter({ requestTimeout: 0 })).toThrow('Invalid RustAdapter option requestTimeout')
  await adapter.close()
})

it('validates adapter limits before starting a native listener', () => {
  for (const limits of [null, [], '10', false]) {
    expect(() => new RustAdapter(limits as never)).toThrow('RustAdapter options')
  }
  for (const name of ['maxConnections', 'maxConcurrentRequests', 'requestTimeout', 'shutdownTimeout', 'maxBodySize']) {
    for (const value of [-1, 1.5, Number.NaN, Infinity, 2 ** 32, '1', null, undefined, 0]) {
      if (name === 'maxBodySize' && value === 0) continue
      expect(() => new RustAdapter({ [name]: value })).toThrow(`Invalid RustAdapter option ${name}`)
    }
  }
  expect(() => new RustAdapter({ maxBodySize: 0 })).not.toThrow()
  expect(() => new RustAdapter({ unknown: 1 } as never)).toThrow('Unknown RustAdapter option')
})

it('normalizes named parameters and rejects unsupported route patterns and features', () => {
  const adapter = new RustAdapter()
  expect(adapter.normalizePath('/a/:one/:two')).toBe('/a/{one}/{two}')
  for (const path of ['/bad/:id?', 'relative', '/foo/*path', '/{id}', '/x/:id(.*)']) {
    expect(() => adapter.normalizePath(path)).toThrow('RustAdapter')
  }
  const sse = () => {}
  Reflect.defineMetadata(SSE_METADATA, true, sse)
  expect(() => adapter.get('/events', sse)).not.toThrow()
  for (const action of [
    () => adapter.setOnRequestHook(),
    () => adapter.setOnResponseHook(),
    () => adapter.initHttpServer({ httpsOptions: {} }),
    () => adapter.enableCors({ origin: () => {} }),
    () => adapter.applyVersionFilter(),
    () => adapter.useStaticAssets(),
    () => adapter.setViewEngine(),
    () => adapter.render(),
  ])
    expect(action).toThrow('RustAdapter does not support')
})

it('streams StreamableFile responses with headers and formats Prometheus metrics', async () => {
  const adapter = new RustAdapter({
    streamChannelCapacity: 8,
    requestId: { header: 'x-correlation-id', trustIncoming: true, echo: true },
    metrics: { latencyBuckets: true },
  })
  const streamRes = new RustResponse()
  adapter.setHeader(streamRes, 'etag', '"v1"')
  adapter.reply(
    streamRes,
    new StreamableFile(Buffer.from('hello stream'), {
      type: 'text/plain',
      disposition: 'inline',
    }),
  )
  expect(await streamRes.finished).toEqual({
    status: 200,
    headers: [
      { name: 'etag', value: '"v1"' },
      { name: 'content-type', value: 'text/plain' },
      { name: 'content-disposition', value: 'inline' },
    ],
    body: Buffer.from('hello stream'),
  })

  expect(adapter.getMetrics()).toMatchObject({
    activeConnections: 0,
    activeRequests: 0,
    activeStreams: 0,
    totalRequests: 0,
  })
  const prom = adapter.getPrometheusMetrics()
  expect(prom).toContain('# TYPE nestjx_http_requests_total counter')
  expect(prom).toContain('nestjx_http_active_streams 0')
  expect(() => adapter.getPrometheusMetrics({ prefix: 'bad-prefix!' })).toThrow(TypeError)
  expect(() => new RustAdapter({ streamChannelCapacity: 0 })).toThrow('streamChannelCapacity')
  expect(() => new RustAdapter({ requestId: { header: 'content-length' } })).toThrow('framing')
})

it('reports writableEnded only after a stream completes', async () => {
  const adapter = new RustAdapter()
  const stream = new PassThrough()
  const response = new RustResponse()

  adapter.reply(response, new StreamableFile(stream))
  stream.write('first chunk')

  expect(response.headersSent).toBe(true)
  expect(response.writableEnded).toBe(false)

  stream.end()
  await response.finished
  expect(response.writableEnded).toBe(true)
})

it('reads the original URL and host and preserves raw JSON when requested', () => {
  const adapter = new RustAdapter()
  const input = {
    id: '1',
    httpVersionMajor: 1,
    method: 'POST',
    path: '/a/b%2Fc',
    route: '/a/{id}',
    params: { id: 'b%2Fc' },
    query: 'tag=1&tag=a+b',
    body: Buffer.from('{"ok":true}'),
    headers: [
      { name: 'host', value: 'example.com:1234' },
      { name: 'content-type', value: 'application/test+json; charset=utf-8' },
    ],
  }
  const req = new RustRequest(input)
  req.parse(input, true)
  expect(adapter.getRequestHostname(req)).toBe('example.com')
  expect(adapter.getRequestMethod(req)).toBe('POST')
  expect(adapter.getRequestUrl(req)).toBe('/a/b%2Fc?tag=1&tag=a+b')
  expect(req.params.id).toBe('b/c')
  expect(req.query.tag).toEqual(['1', 'a b'])
  expect(req.body).toEqual({ ok: true })
  expect(req.rawBody).toBe(input.body)
})

it('preserves repeated incoming set-cookie headers as an array', () => {
  const req = new RustRequest({
    id: '1',
    httpVersionMajor: 1,
    method: 'GET',
    path: '/',
    route: '/',
    params: {},
    query: '',
    body: Buffer.alloc(0),
    headers: [
      { name: 'set-cookie', value: 'first=1' },
      { name: 'set-cookie', value: 'second=2' },
    ],
  })

  expect(req.headers['set-cookie']).toEqual(['first=1', 'second=2'])
})

it('commits exactly once and preserves repeated headers after replacement', async () => {
  const adapter = new RustAdapter()
  const res = new RustResponse()
  expect(adapter.isHeadersSent(res)).toBe(false)
  adapter.status(res, 201)
  adapter.setHeader(res, 'X-Tag', 'old')
  adapter.setHeader(res, 'x-tag', 'one')
  adapter.appendHeader(res, 'X-Tag', 'two')
  expect(adapter.getHeader(res, 'X-TAG')).toEqual(['one', 'two'])
  adapter.reply(res, { ok: true }, 202)
  expect(adapter.isHeadersSent(res)).toBe(true)
  expect(() => adapter.reply(res, 'late')).toThrow('already sent')
  expect(() => res.setHeader('x', 'late')).toThrow('already sent')
  adapter.end(res)
  expect(await res.finished).toEqual({
    status: 202,
    headers: [
      { name: 'x-tag', value: 'one' },
      { name: 'x-tag', value: 'two' },
      { name: 'content-type', value: 'application/json; charset=utf-8' },
    ],
    body: Buffer.from('{"ok":true}'),
  })
})

it('rejects invalid status, header injection and application-controlled HTTP framing', async () => {
  const res = new RustResponse()
  expect(() => res.status(199)).toThrow(RangeError)
  expect(() => res.setHeader('x', 'bad\r\nvalue')).toThrow()
  expect(() => res.setHeader('Content-Length', '1')).toThrow('Hyper')
  res.status(204).send('ignored')
  expect((await res.finished)?.body).toHaveLength(0)
})
