import { existsSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import type { Header, NativeRequest, Options as BindingOptions, Reply, Route, RunningServer } from '../binding.js'

export type { Header, Route, RunningServer, RuntimeMetrics } from '../binding.js'

export type Pem = Buffer | string | { path: string }
export interface TransportOptions {
  tls?: { cert: Pem; key: Pem }
  http2?: boolean | { maxConcurrentStreams?: number }
}
export interface Options extends TransportOptions, Omit<BindingOptions, 'tlsCert' | 'tlsKey' | 'maxConcurrentStreams'> {}

export type Request = NativeRequest
export interface Response {
  status: number
  headers?: Header[]
  body?: Buffer
}
export type Handler = (request: Request) => Promise<Response>

function loadBinding(): typeof import('../binding.js') {
  const platform = process.platform
  const arch = process.arch
  const report = process.report?.getReport() as { header?: { glibcVersionRuntime?: string } } | undefined
  const libc = platform === 'linux' ? report?.header?.glibcVersionRuntime ? 'gnu' : 'musl' : undefined
  const target = `${platform}-${arch}${libc ? `-${libc}` : platform === 'win32' ? '-msvc' : ''}`
  try {
    const require = createRequire(import.meta.url)
    const local = `../nestjx.${target}.node`
    const binding = require(existsSync(new URL(local, import.meta.url)) ? local : `@nestjx/native-${target}`)
    if (binding.BINDING_VERSION !== 2 || typeof binding.listen !== 'function') {
      throw new Error('Incompatible NestJX binding version')
    }
    return binding
  } catch (cause) {
    throw new Error(
      `Missing or incompatible NestJX native binding for ${platform}/${arch}${libc ? ` (${libc})` : ''}. Reinstall with optional dependencies enabled (@nestjx/native-${target}) or rebuild from the NestJX source with bun run build. Express/Fastify fallback is not available.`,
      { cause },
    )
  }
}

const native = loadBinding()

function dispatch(handler: Handler, pending: Set<Reply>) {
  return async (request: NativeRequest, reply: Reply) => {
    try {
      if (reply.cancelled) return reply.fail()
      pending.add(reply)
      const { status, headers = [], body = Buffer.alloc(0) } = await handler(request)
      if (!Number.isInteger(status) || status < 200 || status > 599 || !Buffer.isBuffer(body)) {
        throw new TypeError('Invalid native response')
      }
      reply.finish(status, headers, body)
    } catch {
      reply.fail()
    } finally {
      pending.delete(reply)
    }
  }
}

function snapshotPem(name: string, value: Pem): Pem {
  if (Buffer.isBuffer(value) && value.length) return Buffer.from(value)
  if (typeof value === 'string' && value.trim()) return value
  if (value && typeof value === 'object' && 'path' in value &&
    typeof value.path === 'string' && value.path && Object.keys(value).length === 1) {
    return { path: value.path }
  }
  throw new TypeError(`tls.${name} requires a PEM string, Buffer or { path }`)
}

export function transportOptions(options: TransportOptions): TransportOptions {
  const result: TransportOptions = {}
  if ('tls' in options) {
    const { tls } = options
    if (!tls || typeof tls !== 'object' || Object.keys(tls).some((k) => !['cert', 'key'].includes(k))) {
      throw new TypeError('tls requires { cert, key }')
    }
    result.tls = { cert: snapshotPem('cert', tls.cert), key: snapshotPem('key', tls.key) }
  }
  if ('http2' in options) {
    const { http2 } = options
    if (typeof http2 === 'boolean') {
      result.http2 = http2
    } else {
      if (!http2 || typeof http2 !== 'object' || Array.isArray(http2) ||
        Object.keys(http2).some((key) => key !== 'maxConcurrentStreams')) {
        throw new TypeError('http2 requires a boolean or { maxConcurrentStreams }')
      }
      if ('maxConcurrentStreams' in http2) {
        const max = http2.maxConcurrentStreams
        if (!Number.isInteger(max) || max < 1 || max > 0xffffffff) {
          throw new RangeError('Invalid http2.maxConcurrentStreams')
        }
      }
      result.http2 = { ...http2 }
    }
  }
  return result
}

async function pem(name: string, source: Pem) {
  if (typeof source === 'string') return Buffer.from(source)
  if (Buffer.isBuffer(source)) return source
  try {
    return await readFile(source.path)
  } catch (cause) {
    throw new Error(`Cannot read tls.${name} file "${source.path}"`, { cause })
  }
}

export function createServer(options: Options = {}) {
  const { tls, http2 } = transportOptions(options)
  const { tls: _tls, http2: _http2, ...limits } = options
  for (const [key, value] of Object.entries(limits)) {
    if (key === 'dispatchUnmatched') {
      if (typeof value !== 'boolean') throw new TypeError('Invalid dispatchUnmatched')
    } else if (!['maxConnections', 'maxConcurrentRequests', 'requestTimeoutMs', 'shutdownTimeoutMs', 'maxBodyBytes'].includes(key)) {
      throw new TypeError(`Unknown native option: ${key}`)
    } else if (
      typeof value !== 'number' ||
      !Number.isInteger(value) ||
      value < (key === 'maxBodyBytes' ? 0 : 1) ||
      value > 0xffffffff
    ) {
      throw new RangeError(`Invalid ${key}`)
    }
  }
  const routes: Route[] = []
  let handler: Handler | undefined
  return {
    registerRoute(route: Route) {
      routes.push({ ...route, method: route.method.toUpperCase() })
    },
    setHandler(callback: Handler) {
      handler = callback
    },
    async listen(port = 0, host = '127.0.0.1'): Promise<RunningServer> {
      if (!Number.isInteger(port) || port < 0 || port > 65535) {
        throw new RangeError('Invalid port')
      }
      if (typeof handler !== 'function') throw new Error('Call setHandler before listen')
      const pending = new Set<Reply>()
      const callback = dispatch(handler, pending)
      handler = undefined
      const config: BindingOptions = { ...limits }
      if (http2) {
        const { maxConcurrentStreams = 100 } = http2 === true ? {} : http2
        config.maxConcurrentStreams = maxConcurrentStreams
      }
      if (tls) {
        config.tlsCert = await pem('cert', tls.cert)
        config.tlsKey = await pem('key', tls.key)
      }
      const running = await native.listen(host, port, config, routes, callback)
      return {
        host: running.host,
        port: running.port,
        metrics: () => running.metrics(),
        async stop() {
          try {
            await running.stop()
          } finally {
            // A reachable, never-settling JS promise must not retain a native permit.
            for (const reply of pending) reply.fail()
            pending.clear()
          }
        },
      }
    },
  }
}
