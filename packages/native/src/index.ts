import { existsSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { validateHeaderName } from 'node:http'
import { createRequire } from 'node:module'
import type {
  EdgeOptions as BindingEdgeOptions,
  JwtOptions,
  RateLimitOptions,
  Header,
  NativeRequest,
  Options as BindingOptions,
  Reply,
  Route,
  RunningServer,
  StreamWriter,
} from '../binding.js'

export type { EdgeRoute, RateLimitOptions, Header, LatencyBucket, Route, RunningServer, RuntimeMetrics } from '../binding.js'

export type Pem = Buffer | string | { path: string }
export interface RequestIdOptions {
  header?: string
  trustIncoming?: boolean
  echo?: boolean
}
export interface MetricsOptions {
  latencyBuckets?: boolean
}
export interface CompressionOptions {
  encodings?: Array<'gzip' | 'br' | 'zstd'>
  threshold?: number
  level?: number
}
export interface EdgeOptions extends BindingEdgeOptions {
  jwt?: JwtOptions & { algorithm: 'HS256' | 'RS256' | 'EdDSA' }
}
export interface TransportOptions {
  edge?: EdgeOptions
  tls?: { cert: Pem; key: Pem }
  http2?: boolean | { maxConcurrentStreams?: number }
  requestId?: boolean | RequestIdOptions
  metrics?: boolean | MetricsOptions
}
export interface Options
  extends TransportOptions,
    Omit<
      BindingOptions,
      | 'edge'
      | 'tlsCert'
      | 'tlsKey'
      | 'maxConcurrentStreams'
      | 'requestIdEnabled'
      | 'requestIdHeader'
      | 'requestIdTrustIncoming'
      | 'requestIdEcho'
      | 'latencyMetrics'
      | 'compressionEnabled'
      | 'compressionThreshold'
      | 'compressionLevel'
      | 'compressionGzip'
      | 'compressionBrotli'
      | 'compressionZstd'
    > {}
export interface Options extends TransportOptions {
  compression?: boolean | CompressionOptions
}

export type Request = NativeRequest
export interface Response {
  status: number
  headers?: Header[]
  body?: Buffer
}
export interface ActiveStreamWriter {
  readonly id: number
  readonly closed: boolean
  tryWrite(chunk: Buffer | Uint8Array): number
  ready(): Promise<boolean>
  end(): void
  abort(): void
}
export interface ResponseControl {
  readonly cancelled: boolean
  startStream(
    status: number,
    headers?: Header[],
    contentLength?: number,
    onCancel?: () => void,
  ): ActiveStreamWriter | null
}
export type Handler = (request: Request, control?: ResponseControl) => Promise<Response | undefined>

const FRAMING_HEADERS = new Set([
  'content-length',
  'transfer-encoding',
  'connection',
  'upgrade',
  'trailer',
  'host',
])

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
    if (binding.BINDING_VERSION !== 5 || typeof binding.listen !== 'function') {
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

interface ActiveStreamEntry {
  writer: StreamWriter
  onCancel?: () => void
}

class NativeStreamWriter implements ActiveStreamWriter {
  constructor(
    private readonly writer: StreamWriter,
    private readonly activeStreams: Map<number, ActiveStreamEntry>,
  ) {}

  get id() {
    return this.writer.id
  }

  get closed() {
    return this.writer.closed
  }

  tryWrite(chunk: Buffer | Uint8Array) {
    return this.writer.tryWrite(Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk))
  }

  ready() {
    return this.writer.ready()
  }

  end() {
    this.activeStreams.delete(this.writer.id)
    this.writer.end()
  }

  abort() {
    this.activeStreams.delete(this.writer.id)
    this.writer.abort()
  }
}

class NativeControl implements ResponseControl {
  streamed = false
  entry: ActiveStreamEntry | undefined

  constructor(
    private readonly reply: Reply,
    private readonly activeStreams: Map<number, ActiveStreamEntry>,
  ) {}

  get cancelled() {
    return this.reply.cancelled
  }

  startStream(
    status: number,
    headers: Header[] = [],
    contentLength?: number,
    onCancel?: () => void,
  ): ActiveStreamWriter | null {
    if (!Number.isInteger(status) || status < 200 || status > 599) {
      throw new TypeError('Invalid native response status')
    }
    if (contentLength !== undefined && (!Number.isSafeInteger(contentLength) || contentLength < 0)) {
      throw new RangeError('Invalid contentLength')
    }
    this.streamed = true
    const writer = this.reply.startStream(status, headers, contentLength)
    if (!writer) return null
    const entry: ActiveStreamEntry = onCancel ? { writer, onCancel } : { writer }
    this.entry = entry
    this.activeStreams.set(writer.id, entry)
    return new NativeStreamWriter(writer, this.activeStreams)
  }
}

function dispatch(
  handler: Handler,
  pending: Set<Reply>,
  activeStreams: Map<number, ActiveStreamEntry>,
) {
  return async (request: NativeRequest, reply: Reply) => {
    const control = new NativeControl(reply, activeStreams)
    try {
      if (reply.cancelled) return reply.fail()
      pending.add(reply)
      const response = await handler(request, control)
      if (control.streamed) return
      if (!response) throw new TypeError('Invalid native response')
      const { status, headers = [], body = Buffer.alloc(0) } = response
      if (!Number.isInteger(status) || status < 200 || status > 599 || !Buffer.isBuffer(body)) {
        throw new TypeError('Invalid native response')
      }
      reply.finish(status, headers, body)
    } catch {
      if (control.entry) {
        activeStreams.delete(control.entry.writer.id)
        control.entry.writer.abort()
      } else {
        reply.fail()
      }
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

function validateRequestIdOption(requestId: boolean | RequestIdOptions): boolean | RequestIdOptions {
  if (typeof requestId === 'boolean') return requestId
  if (!requestId || typeof requestId !== 'object' || Array.isArray(requestId)) {
    throw new TypeError('requestId requires a boolean or { header, trustIncoming, echo }')
  }
  for (const key of Object.keys(requestId)) {
    if (!['header', 'trustIncoming', 'echo'].includes(key)) {
      throw new TypeError(`Unknown requestId option: ${key}`)
    }
  }
  if ('header' in requestId) {
    if (typeof requestId.header !== 'string' || !requestId.header.trim()) {
      throw new TypeError('requestId.header must be a non-empty HTTP header name')
    }
    validateHeaderName(requestId.header)
    if (FRAMING_HEADERS.has(requestId.header.toLowerCase())) {
      throw new TypeError(`requestId.header cannot be HTTP framing header "${requestId.header}"`)
    }
  }
  if ('trustIncoming' in requestId && typeof requestId.trustIncoming !== 'boolean') {
    throw new TypeError('requestId.trustIncoming must be a boolean')
  }
  if ('echo' in requestId && typeof requestId.echo !== 'boolean') {
    throw new TypeError('requestId.echo must be a boolean')
  }
  return { ...requestId }
}

function validateMetricsOption(metrics: boolean | MetricsOptions): boolean | MetricsOptions {
  if (typeof metrics === 'boolean') return metrics
  if (!metrics || typeof metrics !== 'object' || Array.isArray(metrics)) {
    throw new TypeError('metrics requires a boolean or { latencyBuckets }')
  }
  for (const key of Object.keys(metrics)) {
    if (key !== 'latencyBuckets') {
      throw new TypeError(`Unknown metrics option: ${key}`)
    }
  }
  if ('latencyBuckets' in metrics && typeof metrics.latencyBuckets !== 'boolean') {
    throw new TypeError('metrics.latencyBuckets must be a boolean')
  }
  return { ...metrics }
}

function checkKeys(value: object, keys: string[], name: string) {
  if (!value || typeof value !== 'object' || Array.isArray(value) ||
    Object.keys(value).some(key => !keys.includes(key))) throw new TypeError(`Invalid ${name} options`)
}

function positive(value: number, name: string) {
  if (!Number.isInteger(value) || value < 1 || value > 0xffffffff) throw new RangeError(`Invalid ${name}`)
}

function checkRateLimit(limit: RateLimitOptions) {
  checkKeys(limit, ['capacity', 'refillPerSecond'], 'rateLimit')
  positive(limit.capacity, 'rateLimit.capacity')
  positive(limit.refillPerSecond, 'rateLimit.refillPerSecond')
}

function snapshotEdge(edge: EdgeOptions): EdgeOptions {
  checkKeys(edge, ['jwt', 'cache', 'rateLimit'], 'edge')
  const { jwt, cache, rateLimit } = edge
  if (jwt !== undefined) {
    checkKeys(jwt, ['algorithm', 'key', 'issuer', 'audience'], 'edge.jwt')
    if (!['HS256', 'RS256', 'EdDSA'].includes(jwt.algorithm) ||
      [jwt.key, jwt.issuer, jwt.audience].some(value => typeof value !== 'string' || !value.trim())) {
      throw new TypeError('edge.jwt requires algorithm, key, issuer and audience')
    }
  }
  if (cache !== undefined) {
    checkKeys(cache, ['maxBytes'], 'edge.cache')
    positive(cache.maxBytes, 'cache.maxBytes')
  }
  if (rateLimit !== undefined) checkRateLimit(rateLimit)
  return structuredClone(edge)
}

export function transportOptions(options: TransportOptions): TransportOptions {
  const result: TransportOptions = {}
  if (options.edge !== undefined) result.edge = snapshotEdge(options.edge)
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
  if ('requestId' in options && options.requestId !== undefined) {
    result.requestId = validateRequestIdOption(options.requestId)
  }
  if ('metrics' in options && options.metrics !== undefined) {
    result.metrics = validateMetricsOption(options.metrics)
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
  const { tls, http2, requestId, metrics, edge } = transportOptions(options)
  const { tls: _tls, http2: _http2, requestId: _requestId, metrics: _metrics, edge: _edge, compression, ...limits } = options
  for (const [key, value] of Object.entries(limits)) {
    if (key === 'dispatchUnmatched') {
      if (typeof value !== 'boolean') throw new TypeError('Invalid dispatchUnmatched')
    } else if (
      ![
        'maxConnections',
        'maxConcurrentRequests',
        'requestTimeoutMs',
        'shutdownTimeoutMs',
        'maxBodyBytes',
        'streamChannelCapacity',
      ].includes(key)
    ) {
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
      if (route.edge !== undefined) {
        checkKeys(route.edge, ['auth', 'rateLimit', 'cacheTtlMs'], 'route edge')
        const { auth, rateLimit, cacheTtlMs } = route.edge
        if (auth !== undefined && typeof auth !== 'boolean') throw new TypeError('Invalid route auth')
        if (rateLimit !== undefined) checkRateLimit(rateLimit)
        if (cacheTtlMs !== undefined) positive(cacheTtlMs, 'route cacheTtlMs')
      }
      routes.push({ ...structuredClone(route), method: route.method.toUpperCase() })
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
      const activeStreams = new Map<number, ActiveStreamEntry>()
      const callback = dispatch(handler, pending, activeStreams)
      handler = undefined
      const config: BindingOptions = { ...limits }
      if (edge) config.edge = edge
      if (compression !== undefined && compression !== false) {
        const normalized = compression === true ? {} : compression
        if (!normalized || typeof normalized !== 'object' || Array.isArray(normalized)) {
          throw new TypeError('compression requires a boolean or { encodings, threshold, level }')
        }
        for (const key of Object.keys(normalized)) {
          if (!['encodings', 'threshold', 'level'].includes(key)) {
            throw new TypeError(`Unknown compression option: ${key}`)
          }
        }
        const encodings = normalized.encodings ?? ['gzip', 'br', 'zstd']
        if (!Array.isArray(encodings) || encodings.length === 0 ||
          encodings.some((encoding) => !['gzip', 'br', 'zstd'].includes(encoding))) {
          throw new TypeError('compression.encodings must contain gzip, br or zstd')
        }
        const threshold = normalized.threshold ?? 1024
        const level = normalized.level ?? 5
        if (!Number.isInteger(threshold) || threshold < 1 || threshold > 0xffffffff) {
          throw new RangeError('Invalid compression.threshold')
        }
        if (!Number.isInteger(level) || level < 0 || level > 11) {
          throw new RangeError('Invalid compression.level')
        }
        config.compressionEnabled = true
        config.compressionThreshold = threshold
        config.compressionLevel = level
        config.compressionGzip = encodings.includes('gzip')
        config.compressionBrotli = encodings.includes('br')
        config.compressionZstd = encodings.includes('zstd')
      }
      if (http2) {
        const { maxConcurrentStreams = 100 } = http2 === true ? {} : http2
        config.maxConcurrentStreams = maxConcurrentStreams
      }
      if (requestId !== undefined) {
        if (typeof requestId === 'boolean') {
          config.requestIdEnabled = requestId
        } else {
          config.requestIdEnabled = true
          if (requestId.header !== undefined) config.requestIdHeader = requestId.header
          if (requestId.trustIncoming !== undefined) {
            config.requestIdTrustIncoming = requestId.trustIncoming
          }
          if (requestId.echo !== undefined) config.requestIdEcho = requestId.echo
        }
      }
      if (metrics !== undefined) {
        config.latencyMetrics =
          typeof metrics === 'boolean' ? metrics : (metrics.latencyBuckets ?? true)
      }
      if (tls) {
        config.tlsCert = await pem('cert', tls.cert)
        config.tlsKey = await pem('key', tls.key)
      }
      const running = await native.listen(
        host,
        port,
        config,
        routes,
        callback,
        (closeId: number) => {
          const disconnected = closeId > 0
          const streamId = Math.abs(closeId)
          const entry = activeStreams.get(streamId)
          if (!entry) return
          activeStreams.delete(streamId)
          entry.writer.abort()
          if (disconnected) {
            entry.onCancel?.()
          }
        },
      )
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
            for (const entry of activeStreams.values()) {
              entry.writer.abort()
              entry.onCancel?.()
            }
            activeStreams.clear()
          }
        },
      }
    },
  }
}
