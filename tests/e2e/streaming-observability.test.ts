import 'reflect-metadata'
import { execFileSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { once } from 'node:events'
import { createReadStream, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { request as httpRequest } from 'node:http'
import { type ClientHttp2Session, connect, constants as h2Constants } from 'node:http2'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PassThrough, Readable } from 'node:stream'
import {
  Controller,
  Get,
  Header,
  Headers,
  HttpException,
  type INestApplication,
  type MessageEvent,
  Module,
  Req,
  Sse,
  StreamableFile,
} from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { RustAdapter, type RustAdapterOptions, type RustRequest } from '@nestjx/platform-rust'
import { finalize, interval, map, type Observable, Subject } from 'rxjs'
import { afterEach, expect, it, vi } from 'vitest'

const pem = execFileSync(
  'cargo',
  ['run', '--quiet', '--locked', '-p', 'nestjx-http', '--example', 'test_certificate'],
  { encoding: 'utf8' },
)
const split = pem.indexOf('-----BEGIN PRIVATE KEY-----')
const cert = pem.slice(0, split)
const key = Buffer.from(pem.slice(split))

let app: INestApplication | undefined
let tempDir: string | undefined

afterEach(async () => {
  await app?.close()
  app = undefined
  if (tempDir) {
    rmSync(tempDir, { recursive: true, force: true })
    tempDir = undefined
  }
})

@Controller()
class StreamingController {
  sseTeardowns = 0
  lastSseTeardown = Promise.withResolvers<void>()
  slowProducerChunks = 0
  readonly subject = new Subject<MessageEvent>()
  adapter!: RustAdapter
  filePath!: string
  fileSize = 0

  @Get('id')
  id(@Req() req: RustRequest, @Headers('x-request-id') incoming?: string) {
    return { id: req.id, incoming }
  }

  @Get('fail')
  fail() {
    throw new HttpException('expected client error', 418)
  }

  readonly slowGate = Promise.withResolvers<void>()

  @Get('slow')
  async slow() {
    await this.slowGate.promise
    return 'late'
  }

  readonly holdEntered = Promise.withResolvers<void>()
  readonly holdRelease = Promise.withResolvers<void>()

  @Get('hold')
  async hold() {
    this.holdEntered.resolve()
    await this.holdRelease.promise
    return 'held'
  }

  @Get('metrics')
  @Header('Content-Type', 'text/plain; version=0.0.4; charset=utf-8')
  metrics() {
    return this.adapter.getPrometheusMetrics()
  }

  @Get('file')
  @Header('ETag', '"payload-v1"')
  file() {
    return new StreamableFile(createReadStream(this.filePath), {
      type: 'application/octet-stream',
      disposition: 'attachment; filename="payload.bin"',
      length: this.fileSize,
    })
  }

  readonly chunkedTotal = 512
  readonly chunkedSize = 64 * 1024

  @Get('chunked-stream')
  @Header('ETag', '"chunked-v1"')
  chunkedStream() {
    const { chunkedSize: size } = this
    let remaining = this.chunkedTotal
    this.slowProducerChunks = 0
    const readable = new Readable({
      highWaterMark: size,
      read: () => {
        if (remaining === 0) {
          readable.push(null)
          return
        }
        remaining--
        this.slowProducerChunks++
        readable.push(Buffer.alloc(size, 0x61 + (remaining % 26)))
      },
    })
    return new StreamableFile(readable, { type: 'application/octet-stream' })
  }

  @Get('missing-file')
  missingFile() {
    return new StreamableFile(createReadStream(join(tmpdir(), `missing-${Date.now()}.bin`)))
  }

  @Get('mid-error')
  midError() {
    const stream = new PassThrough()
    setTimeout(() => {
      stream.write('partial')
      setTimeout(() => stream.destroy(new Error('disk error')), 15)
    }, 10)
    return new StreamableFile(stream, { type: 'text/plain' }).setErrorLogger(() => undefined)
  }

  @Sse('sse')
  sse(): Observable<MessageEvent> {
    this.lastSseTeardown = Promise.withResolvers<void>()
    return interval(30).pipe(
      map((seq) => ({
        id: String(seq + 1),
        type: 'tick',
        retry: 1500,
        data: seq === 0 ? 'hello' : { seq },
      })),
      finalize(() => {
        this.sseTeardowns++
        this.lastSseTeardown.resolve()
      }),
    )
  }

  @Sse('sse-live')
  sseLive(): Observable<MessageEvent> {
    this.lastSseTeardown = Promise.withResolvers<void>()
    return this.subject.asObservable().pipe(
      finalize(() => {
        this.sseTeardowns++
        this.lastSseTeardown.resolve()
      }),
    )
  }
}

@Module({ controllers: [StreamingController] })
class StreamingModule {}

async function setup(options: RustAdapterOptions = {}) {
  tempDir = mkdtempSync(join(tmpdir(), 'nestjx-stream-e2e-'))
  const filePath = join(tempDir, 'payload.bin')
  const payload = randomBytes(6 * 1024 * 1024 + 321) // ~6 MiB unaligned
  writeFileSync(filePath, payload)
  const adapter = new RustAdapter(options)
  app = await NestFactory.create(StreamingModule, adapter, { logger: false, abortOnError: false })
  const ctrl = app.get(StreamingController)
  ctrl.adapter = adapter
  ctrl.filePath = filePath
  ctrl.fileSize = payload.length
  await app.listen(0, '127.0.0.1')
  const url = await app.getUrl()
  return { adapter, ctrl, url, payload }
}

function sha256(buf: Buffer) {
  return createHash('sha256').update(buf).digest('hex')
}

it('streams @Sse() events in real time over HTTP/1.1 and HTTPS/HTTP/2 and invokes RxJS teardown on disconnect', async () => {
  for (const protocol of ['http1', 'h2'] as const) {
    const { adapter, ctrl, url } = await setup(
      protocol === 'h2'
        ? { tls: { cert, key }, http2: { maxConcurrentStreams: 8 } }
        : {},
    )
    let session: ClientHttp2Session | undefined
    try {
      const beforeTeardowns = ctrl.sseTeardowns
      let received = ''

      if (protocol === 'http1') {
        const ac = new AbortController()
        const response = await fetch(`${url}/sse`, { signal: ac.signal })
        expect(response.status).toBe(200)
        expect(response.headers.get('content-type')).toContain('text/event-stream')
        expect(response.headers.get('cache-control')).toContain('no-cache')
        expect(adapter.getMetrics().activeStreams).toBe(1)

        const reader = response.body?.getReader()
        expect(reader).toBeDefined()
        if (!reader) return
        const decoder = new TextDecoder()
        while (!received.includes('event: tick') || !received.includes('"seq":1')) {
          const { value, done } = await reader.read()
          if (done) break
          received += decoder.decode(value, { stream: true })
        }
        ac.abort()
        await reader.cancel().catch(() => undefined)
      } else {
        session = connect(url, { ca: cert, servername: 'localhost' })
        await once(session, 'remoteSettings')
        const stream = session.request({ ':path': '/sse', ':method': 'GET' })
        const headers = await new Promise<Record<string, unknown>>((resolve, reject) => {
          stream.once('response', resolve)
          stream.once('error', reject)
        })
        expect(headers[':status']).toBe(200)
        expect(String(headers['content-type'])).toContain('text/event-stream')
        expect(String(headers['cache-control'])).toContain('no-cache')
        expect(adapter.getMetrics().activeStreams).toBe(1)

        await new Promise<void>((resolve) => {
          stream.on('data', (chunk: Buffer) => {
            received += chunk.toString('utf8')
            if (received.includes('event: tick') && received.includes('"seq":1')) {
              resolve()
            }
          })
        })
        stream.close(h2Constants.NGHTTP2_CANCEL)
      }

      expect(received).toContain('id: 1\n')
      expect(received).toContain('event: tick\n')
      expect(received).toContain('retry: 1500\n')
      expect(received).toContain('data: hello\n')
      expect(received).toContain('data: {"seq":1}\n')

      await ctrl.lastSseTeardown.promise
      expect(ctrl.sseTeardowns).toBe(beforeTeardowns + 1)
      await vi.waitFor(() =>
        expect(adapter.getMetrics()).toMatchObject({
          activeStreams: 0,
          activeRequests: 0,
          callbacks: 0,
        }),
      )
      expect(adapter.getMetrics().totalStreamDisconnects).toBeGreaterThanOrEqual(1)
    } finally {
      session?.destroy()
      await app?.close()
      app = undefined
    }
  }
})

it('gracefully terminates long-lived @Sse() connections on app.close() with RxJS teardown', async () => {
  const { adapter, ctrl, url } = await setup({ shutdownTimeout: 1000 })
  const response = await fetch(`${url}/sse-live`)
  expect(response.status).toBe(200)
  const reader = response.body?.getReader()
  expect(reader).toBeDefined()
  if (!reader) return
  const decoder = new TextDecoder()

  ctrl.subject.next({ id: 'live-1', data: { ok: true } })
  let text = ''
  while (!text.includes('live-1')) {
    const { value, done } = await reader.read()
    if (done) break
    text += decoder.decode(value, { stream: true })
  }
  expect(text).toContain('id: live-1\n')
  expect(adapter.getMetrics().activeStreams).toBe(1)

  const started = performance.now()
  await app?.close()
  const elapsedMs = performance.now() - started
  app = undefined
  expect(elapsedMs).toBeLessThan(800)
  await ctrl.lastSseTeardown.promise
  expect(ctrl.sseTeardowns).toBe(1)
  expect(adapter.getMetrics()).toMatchObject({
    activeStreams: 0,
    activeRequests: 0,
    callbacks: 0,
  })
  await reader.cancel().catch(() => undefined)
})

it('streams multi-MB StreamableFile with exact SHA-256 integrity and headers over HTTP/1.1 and HTTP/2', async () => {
  const expectedHash = (buf: Buffer) => sha256(buf)

  // HTTP/1.1
  {
    const { adapter, url, payload } = await setup()
    const head = await fetch(`${url}/file`, { method: 'HEAD' })
    expect(head.status).toBe(200)
    expect(head.headers.get('content-type')).toBe('application/octet-stream')
    expect(head.headers.get('content-disposition')).toBe('attachment; filename="payload.bin"')
    expect(head.headers.get('content-length')).toBe(String(payload.length))
    expect(head.headers.get('etag')).toBe('"payload-v1"')
    expect((await head.arrayBuffer()).byteLength).toBe(0)

    const res = await fetch(`${url}/file`)
    expect(res.status).toBe(200)
    expect(res.headers.get('content-type')).toBe('application/octet-stream')
    expect(res.headers.get('content-disposition')).toBe('attachment; filename="payload.bin"')
    expect(res.headers.get('content-length')).toBe(String(payload.length))
    expect(res.headers.get('etag')).toBe('"payload-v1"')
    const received = Buffer.from(await res.arrayBuffer())
    expect(received.length).toBe(payload.length)
    expect(sha256(received)).toBe(expectedHash(payload))
    expect((await fetch(`${url}/missing-file`)).status).toBe(400)
    await vi.waitFor(() =>
      expect(adapter.getMetrics()).toMatchObject({ activeStreams: 0, callbacks: 0 }),
    )
    await app?.close()
    app = undefined
  }

  // HTTPS / HTTP/2
  {
    const { adapter, url, payload } = await setup({
      tls: { cert, key },
      http2: { maxConcurrentStreams: 4 },
    })
    const session = connect(url, { ca: cert, servername: 'localhost' })
    try {
      await once(session, 'remoteSettings')
      const stream = session.request({ ':path': '/file', ':method': 'GET' })
      const chunks: Buffer[] = []
      const headers = await new Promise<Record<string, unknown>>((resolve, reject) => {
        stream.once('response', resolve)
        stream.once('error', reject)
      })
      await new Promise<void>((resolve, reject) => {
        stream.on('data', (c: Buffer) => chunks.push(c))
        stream.once('end', resolve)
        stream.once('error', reject)
      })
      expect(headers[':status']).toBe(200)
      expect(headers['content-disposition']).toBe('attachment; filename="payload.bin"')
      expect(headers['content-length']).toBe(String(payload.length))
      expect(headers.etag).toBe('"payload-v1"')
      const received = Buffer.concat(chunks)
      expect(sha256(received)).toBe(expectedHash(payload))
      await vi.waitFor(() =>
        expect(adapter.getMetrics()).toMatchObject({ activeStreams: 0, callbacks: 0 }),
      )
    } finally {
      session.destroy()
    }
  }
})

it('enforces bounded backpressure on slow readers and leaks zero resources across aborted streams', async () => {
  const { adapter, ctrl, url } = await setup({ streamChannelCapacity: 2 })
  const port = Number(new URL(url).port)

  // Pause reading on the client socket to force bounded channel backpressure in Rust & Node.
  const chunks: Buffer[] = []
  let producedWhilePaused = 0
  await new Promise<void>((resolve, reject) => {
    const req = httpRequest({ host: '127.0.0.1', port, path: '/chunked-stream', method: 'GET' }, (res) => {
      expect(res.statusCode).toBe(200)
      res.pause()
      setTimeout(() => {
        producedWhilePaused = ctrl.slowProducerChunks
        res.on('data', (c: Buffer) => chunks.push(c))
        res.once('end', resolve)
        res.once('error', reject)
        res.resume()
      }, 150)
    })
    req.on('error', reject)
    req.end()
  })
  // The 32 MiB producer must stop well below halfway while the client is paused.
  expect(producedWhilePaused).toBeLessThan(ctrl.chunkedTotal / 2)
  expect(Buffer.concat(chunks).length).toBe(ctrl.chunkedTotal * ctrl.chunkedSize)

  // Stress-abort 20 concurrent streams mid-flight and verify zero leaks.
  await Promise.all(
    Array.from({ length: 20 }, async () => {
      const ac = new AbortController()
      const res = await fetch(`${url}/sse`, { signal: ac.signal })
      const reader = res.body?.getReader()
      if (reader) {
        await reader.read()
        ac.abort()
        await reader.cancel().catch(() => undefined)
      }
    }),
  )

  // Mid-stream Readable error aborts cleanly.
  await expect(fetch(`${url}/mid-error`).then((r) => r.arrayBuffer())).rejects.toThrow()

  await vi.waitFor(() =>
    expect(adapter.getMetrics()).toMatchObject({
      activeStreams: 0,
      activeRequests: 0,
      callbacks: 0,
    }),
  )
  expect(adapter.getMetrics().totalStreamDisconnects).toBeGreaterThanOrEqual(20)
})

it('propagates configurable x-request-id and exposes accurate Prometheus /metrics', async () => {
  // Default request-id behavior: accepts safe incoming, replaces unsafe incoming, echoes on response.
  {
    const { ctrl, url } = await setup({ maxConcurrentRequests: 1, requestTimeout: 100 })
    const customId = await fetch(`${url}/id`, { headers: { 'x-request-id': 'req-trace_42' } })
    expect(customId.headers.get('x-request-id')).toBe('req-trace_42')
    expect(await customId.json()).toEqual({ id: 'req-trace_42', incoming: 'req-trace_42' })

    const unsafeId = await fetch(`${url}/id`, { headers: { 'x-request-id': 'bad id with spaces' } })
    const generated = unsafeId.headers.get('x-request-id')
    expect(generated).toBeTruthy()
    expect(generated).not.toContain('bad')
    expect(await unsafeId.json()).toMatchObject({ id: generated })

    expect((await fetch(`${url}/fail`)).status).toBe(418)
    expect((await fetch(`${url}/missing`)).status).toBe(404)
    try {
      expect((await fetch(`${url}/slow`)).status).toBe(504)
    } finally {
      ctrl.slowGate.resolve()
    }

    await vi.waitFor(() => expect(ctrl.adapter.getMetrics().callbacks).toBe(0))
    const hold = fetch(`${url}/hold`)
    await ctrl.holdEntered.promise
    expect((await fetch(`${url}/id`)).status).toBe(503)
    ctrl.holdRelease.resolve()
    expect((await hold).status).toBe(200)

    const metricsRes = await fetch(`${url}/metrics`)
    expect(metricsRes.status).toBe(200)
    expect(metricsRes.headers.get('content-type')).toBe('text/plain; version=0.0.4; charset=utf-8')
    const body = await metricsRes.text()
    expect(body).toContain('# TYPE nestjx_http_requests_total counter')
    expect(body).toContain('# TYPE nestjx_http_responses_total counter')
    expect(body).toContain('nestjx_http_responses_total{status="2xx"} 3')
    expect(body).toContain('nestjx_http_responses_total{status="4xx"} 2')
    expect(body).toContain('nestjx_http_responses_total{status="5xx"} 2')
    expect(body).toContain('nestjx_http_timeouts_total 1')
    expect(body).toContain('nestjx_http_rejected_overload_total 1')
    expect(body).toContain('# TYPE nestjx_http_request_duration_seconds histogram')
    expect(body).toContain('nestjx_http_request_duration_seconds_bucket{le="+Inf"} 7')
    expect(body).toContain('nestjx_http_request_duration_seconds_count 7')

    await app?.close()
    app = undefined
  }

  // Custom header + trustIncoming: false + echo: false
  {
    const { url } = await setup({
      requestId: { header: 'x-correlation-id', trustIncoming: false, echo: false },
    })
    const res = await fetch(`${url}/id`, { headers: { 'x-correlation-id': 'ignored-id' } })
    expect(res.headers.get('x-correlation-id')).toBeNull()
    expect(await res.json()).toMatchObject({ id: '1' })
  }
})
