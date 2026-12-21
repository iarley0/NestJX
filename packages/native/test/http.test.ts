import { execFile, execFileSync } from 'node:child_process'
import { request } from 'node:http'
import { setTimeout as delay } from 'node:timers/promises'
import { promisify } from 'node:util'
import { afterEach, expect, it, vi } from 'vitest'
import { createServer, type Handler, type Options, type RunningServer } from '../src/index.js'

let running: RunningServer

async function start(handler: Handler, options?: Options) {
  const server = createServer(options)
  server.registerRoute({ method: 'GET', path: '/items/{id}' })
  server.registerRoute({ method: 'GET', path: '/items/latest' })
  server.registerRoute({ method: 'POST', path: '/items/{id}' })
  server.setHandler(handler)
  running = await server.listen(0)
  expect(running.host).toBe('127.0.0.1')
  expect(running.port).toBeGreaterThan(0)
}

afterEach(async () => {
  await running.stop()
  expect(running.metrics()).toMatchObject({ connections: 0, active: 0 })
})

function send(path: string, body?: Buffer, signal?: AbortSignal) {
  return new Promise<{
    status: number | undefined
    body: Buffer
    cookies?: string[] | undefined
    id: string | string[] | undefined
  }>((resolve, reject) => {
    const req = request(
      {
        host: running.host,
        port: running.port,
        path,
        method: body ? 'POST' : 'GET',
        headers: { 'x-repeat': ['a', 'b'] },
        signal,
      },
      (res) => {
        const chunks: Buffer[] = []
        res.on('data', (chunk) => chunks.push(chunk))
        res.on('error', reject)
        res.on('end', () =>
          resolve({
            status: res.statusCode,
            body: Buffer.concat(chunks),
            cookies: res.headers['set-cookie'],
            id: res.headers['x-request-id'],
          }),
        )
      },
    )
    req.on('error', reject)
    req.end(body)
  })
}

it('dispatches concurrent GET and POST with independent IDs, raw queries, UTF-8 JSON and binary Buffers', async () => {
  const cookies = ['a=1; HttpOnly', 'b=2; Path=/']
  const json = Buffer.from(JSON.stringify({ text: 'Olá, 世界 👋' }))
  const binary = Buffer.from([0, 255, 128, 13, 10, 42])
  let peak = 0
  await start(async (req) => {
    peak = Math.max(peak, running.metrics().active)
    await delay(15)
    const repeated = req.headers.filter((h) => h.name === 'x-repeat').map((h) => h.value)
    if (req.method === 'POST') {
      const body =
        req.params.id === 'json'
          ? Buffer.from(JSON.stringify(JSON.parse(req.body.toString())))
          : req.body
      return { status: 201, body, headers: cookies.map((value) => ({ name: 'Set-Cookie', value })) }
    }
    return {
      status: 200,
      body: Buffer.from(
        JSON.stringify({
          id: req.id,
          query: req.query,
          params: req.params,
          route: req.route,
          repeated,
          buffer: Buffer.isBuffer(req.body),
        }),
      ),
    }
  })
  const [get, latest, post, bytes] = await Promise.all([
    send('/items/42?x=a%2Fb&x=2'),
    send('/items/latest'),
    send('/items/json', json),
    send('/items/raw', binary),
  ])
  expect(peak).toBeGreaterThan(1)
  expect(get.status).toBe(200)
  expect(JSON.parse(get.body.toString())).toEqual({
    id: get.id,
    query: 'x=a%2Fb&x=2',
    params: { id: '42' },
    route: '/items/{id}',
    repeated: ['a', 'b'],
    buffer: true,
  })
  expect(JSON.parse(latest.body.toString()).route).toBe('/items/latest')
  expect(post.status).toBe(201)
  expect(post.body).toEqual(json)
  expect(bytes.body).toEqual(binary)
  expect(bytes.cookies).toEqual(cookies)
  const ids = [get.id, latest.id, post.id, bytes.id]
  expect(ids.every(Boolean)).toBe(true)
  expect(new Set(ids).size).toBe(4)
  expect(running.metrics().requests).toBe(4)
})

it('preserves repeated incoming Set-Cookie headers as distinct N-API values', async () => {
  let receivedCookies: string[] = []
  const server = createServer()
  server.registerRoute({ method: 'GET', path: '/cookies' })
  server.setHandler(async (req) => {
    receivedCookies = req.headers
      .filter((header) => header.name.toLowerCase() === 'set-cookie')
      .map((header) => header.value)
    return { status: 204 }
  })
  running = await server.listen(0)

  const response = await new Promise<number | undefined>((resolve, reject) => {
    const req = request(
      {
        host: running.host,
        port: running.port,
        path: '/cookies',
        headers: { 'set-cookie': ['first=1', 'second=2'] },
      },
      (res) => {
        res.resume()
        res.on('error', reject)
        res.on('end', () => resolve(res.statusCode))
      },
    )
    req.on('error', reject)
    req.end()
  })

  expect(response).toBe(204)
  expect(receivedCookies).toEqual(['first=1', 'second=2'])
})

it('rejects oversized and unmatched requests before JS', async () => {
  const handler = vi.fn(async () => ({ status: 200 }))
  await start(handler, { maxBodyBytes: 3 })
  expect((await send('/items/1', Buffer.alloc(4))).status).toBe(413)
  expect((await send('/missing')).status).toBe(404)
  expect(handler).not.toHaveBeenCalled()
  expect(running.metrics().rejected).toBe(2)
})

it('contains throws, rejections and invalid response headers', async () => {
  await start((req) => {
    switch (req.params.id) {
      case 'throw':
        throw new Error('private stack')
      case 'reject':
        return Promise.reject(new Error('private stack'))
      case 'invalid':
        return Promise.resolve({ status: 200, headers: [{ name: 'x', value: 'bad\r\nvalue' }] })
      case 'framing':
        return Promise.resolve({ status: 200, headers: [{ name: 'Content-Length', value: '100' }] })
      default:
        return Promise.resolve({ status: 204 })
    }
  })
  for (const path of ['throw', 'reject', 'invalid', 'framing']) {
    const res = await send(`/items/${path}`)
    expect(res.status).toBe(500)
    expect(res.body.toString()).toBe('Internal Server Error')
  }
  expect((await send('/items/ok')).status).toBe(204)
  expect(running.metrics().failed).toBe(4)
})

it('bounds unsettled JS after timeout and ignores the late result', async () => {
  const slow = Promise.withResolvers<void>()
  await start(
    async (req) => {
      if (req.params.id === 'slow') await slow.promise
      return { status: 200, body: Buffer.from(req.path) }
    },
    { requestTimeoutMs: 120, maxConcurrentRequests: 1 },
  )
  expect((await send('/items/slow')).status).toBe(504)
  expect(running.metrics()).toMatchObject({ active: 0, callbacks: 1 })
  expect((await send('/items/busy')).status).toBe(503)
  slow.resolve()
  const res = await send('/items/next')
  expect(res.body.toString()).toBe('/items/next')
  expect(running.metrics()).toMatchObject({ timedOut: 1, rejected: 1, active: 0, callbacks: 0 })
})

it('drops a disconnected waiter, stops cleanly and ignores late rejection', async () => {
  const slow = Promise.withResolvers<void>()
  const entered = Promise.withResolvers<void>()
  await start(async () => {
    entered.resolve()
    await slow.promise
    return { status: 200 }
  })
  const client = new AbortController()
  const response = send('/items/slow', undefined, client.signal)
  await entered.promise
  client.abort()
  await expect(response).rejects.toMatchObject({ name: 'AbortError' })
  await vi.waitFor(() => expect(running.metrics().active).toBe(0))
  await running.stop()
  slow.reject(new Error('late'))
  await delay(0)
  expect(running.metrics()).toMatchObject({ timedOut: 0, failed: 0 })
})

it('drains an in-flight JS handler before stop resolves', async () => {
  const entered = Promise.withResolvers<void>()
  const resume = Promise.withResolvers<void>()
  await start(async () => {
    entered.resolve()
    await resume.promise
    return { status: 200, body: Buffer.from('done') }
  })
  const response = send('/items/1')
  await entered.promise
  const stopped = running.stop()
  resume.resolve()
  expect((await response).body.toString()).toBe('done')
  await stopped
  await expect(send('/items/2')).rejects.toThrow()
})

it('admits a configured burst larger than the callback queue without overflowing it', async () => {
  let first = true
  await start(
    async () => {
      if (first) {
        first = false
        // Let the independent client fill the queue while JS cannot drain it.
        Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 250)
      }
      return { status: 204 }
    },
    { maxConcurrentRequests: 160 },
  )
  const { stdout } = await promisify(execFile)(
    process.execPath,
    [
      '-e',
      `
        const url = 'http://127.0.0.1:${running.port}/items/queued'
        Promise.all(Array.from({ length: 160 }, () => fetch(url))).then(responses =>
          console.log(responses.filter(r => r.status === 204).length))
      `,
    ],
    { timeout: 4000 },
  )
  expect(stdout.trim()).toBe('160')
  expect(running.metrics()).toMatchObject({ rejected: 0, callbacks: 0 })
})

it('releases expired queued callbacks even when the JS thread was stalled', async () => {
  const handler = vi.fn(async () => ({ status: 204 }))
  await start(handler, { requestTimeoutMs: 150, maxConcurrentRequests: 1 })
  // Keep the server JS thread occupied until a separate client observes Rust's timeout.
  const result = execFileSync(
    process.execPath,
    [
      '-e',
      `
    fetch('http://127.0.0.1:${running.port}/items/queued').then(r => console.log(r.status))
  `,
    ],
    { timeout: 3000, encoding: 'utf8' },
  )
  expect(result.trim()).toBe('504')
  await delay(20)
  expect(handler).not.toHaveBeenCalled()
  expect((await send('/items/next')).status).toBe(204)
})

it('can forward route misses to a framework without bypassing body limits', async () => {
  await start(async (req) => ({
    status: req.route === '' ? 404 : 200,
    body: Buffer.from(req.path),
  }), { dispatchUnmatched: true, maxBodyBytes: 3 })
  const missing = await send('/missing')
  expect(missing.status).toBe(404)
  expect(missing.body.toString()).toBe('/missing')
  expect((await send('/missing', Buffer.alloc(4))).status).toBe(413)
})

it('force-closes stuck handlers and releases their replies before a late settlement', async () => {
  const entered = Promise.withResolvers<void>()
  const slow = Promise.withResolvers<void>()
  await start(async () => {
    entered.resolve()
    await slow.promise
    return { status: 200 }
  }, { shutdownTimeoutMs: 50 })
  const response = expect(send('/items/stuck')).rejects.toThrow()
  await entered.promise
  try {
    await running.stop()
    await response
    expect(running.metrics()).toMatchObject({ active: 0, callbacks: 0, connections: 0 })
  } finally {
    slow.resolve()
  }
})

it('streams chunks with backpressure, cancels on disconnect and updates expanded metrics', async () => {
  const cancelled = Promise.withResolvers<void>()
  await start(
    async (req, control) => {
      if (req.params.id === 'stream') {
        const writer = control?.startStream(200, [{ name: 'content-type', value: 'text/plain' }], 10)
        expect(writer).toBeTruthy()
        expect(writer?.tryWrite(Buffer.from('hello'))).toBe(0)
        expect(writer?.tryWrite(Buffer.from('world'))).toBe(0)
        writer?.end()
        return undefined
      }
      if (req.params.id === 'abort') {
        const writer = control?.startStream(
          200,
          [{ name: 'content-type', value: 'text/event-stream' }],
          undefined,
          () => cancelled.resolve(),
        )
        expect(writer?.tryWrite(Buffer.from('data: hi\n\n'))).toBe(0)
        return undefined
      }
      return { status: 404 }
    },
    { streamChannelCapacity: 4 },
  )

  const streamed = await send('/items/stream')
  expect(streamed.status).toBe(200)
  expect(streamed.body.toString()).toBe('helloworld')

  const ac = new AbortController()
  const req = request(
    { host: running.host, port: running.port, path: '/items/abort', method: 'GET', signal: ac.signal },
    (res) => {
      res.once('data', () => {
        ac.abort()
      })
      res.on('error', () => {})
    },
  )
  req.on('error', () => {})
  req.end()
  await cancelled.promise

  await vi.waitFor(() =>
    expect(running.metrics()).toMatchObject({
      activeStreams: 0,
      activeRequests: 0,
      callbacks: 0,
      totalStreamDisconnects: 1,
      totalResponses2xx: 2,
    }),
  )
  expect(running.metrics().requestDurationCount).toBe(2)
  expect(running.metrics().requestDurationBuckets.length).toBeGreaterThan(0)
})

it('releases streamed HEAD state and capacity when the handler leaves its writer open', async () => {
  let headRequests = 0
  const server = createServer({ maxConcurrentRequests: 1 })
  server.registerRoute({ method: 'HEAD', path: '/items/{id}' })
  server.registerRoute({ method: 'GET', path: '/items/{id}' })
  server.setHandler(async (req, control) => {
    if (req.method === 'HEAD') {
      headRequests += 1
      expect(control?.startStream(200)).toBeTruthy()
      return undefined
    }
    return { status: 200, body: Buffer.from('available') }
  })
  running = await server.listen(0)

  for (let index = 0; index < 20; index += 1) {
    const response = await new Promise<{ status: number | undefined; body: Buffer }>(
      (resolve, reject) => {
        const req = request(
          { host: running.host, port: running.port, path: '/items/head', method: 'HEAD' },
          (res) => {
            const chunks: Buffer[] = []
            res.on('data', (chunk) => chunks.push(chunk))
            res.on('error', reject)
            res.on('end', () => resolve({ status: res.statusCode, body: Buffer.concat(chunks) }))
          },
        )
        req.on('error', reject)
        req.end()
      },
    )
    expect(response, `HEAD request ${index + 1}`).toEqual({ status: 200, body: Buffer.alloc(0) })
  }

  expect(headRequests).toBe(20)
  expect((await send('/items/after-head')).body.toString()).toBe('available')
  expect(running.metrics()).toMatchObject({ activeStreams: 0, activeRequests: 0 })
})

it('strips untrusted edge headers even without configured layers', async () => {
  await start(async request => ({
    status: 200,
    body: Buffer.from(JSON.stringify(request.headers.map(field => field.name))),
  }))
  const res = await fetch(`http://127.0.0.1:${running.port}/items/latest`, {
    headers: { 'x-nestjx-auth-claims': 'forged', 'x-nestjx-rate-remaining': '42' },
  })
  const headers = await res.json()
  expect(headers).not.toContain('x-nestjx-auth-claims')
  expect(headers).not.toContain('x-nestjx-rate-remaining')
  expect(res.headers.has('x-ratelimit-remaining')).toBe(false)
})
