import { EventEmitter } from 'node:events'
import { STATUS_CODES, validateHeaderName, validateHeaderValue } from 'node:http'
import { parse } from 'node:querystring'
import { BadRequestException, PayloadTooLargeException, StreamableFile } from '@nestjs/common'
import type { ActiveStreamWriter, Header, Request, Response, ResponseControl, RuntimeMetrics } from '@nestjx/native'

export class RustRequest {
  readonly id: string
  readonly authClaims?: Readonly<Record<string, unknown>>
  readonly httpVersionMajor: number
  readonly method: string
  readonly path: string
  readonly url: string
  readonly query: ReturnType<typeof parse>
  readonly params: Record<string, string>
  readonly headers: {
    [name: string]: string | string[] | undefined
    [name: `x-${string}`]: string | undefined
    host?: string
  } = Object.create(null)
  body: unknown
  rawBody?: Buffer
  file?: UploadedFile
  files?: UploadedFile[]
  private readonly multipart: MultipartOptions | undefined

  constructor(request: Request, multipart?: MultipartOptions) {
    this.multipart = multipart
    this.id = request.id
    this.httpVersionMajor = request.httpVersionMajor ?? 1
    this.method = request.method
    this.path = request.path
    this.url = request.query ? `${request.path}?${request.query}` : request.path
    this.query = parse(request.query)
    this.params = request.params
    for (const { name, value } of request.headers) {
      const previous = this.headers[name]
      if (name === 'set-cookie') {
        this.headers[name] = previous === undefined ? [value] : [...(Array.isArray(previous) ? previous : [previous]), value]
        continue
      }
      const separator = name === 'cookie' ? '; ' : ', '
      this.headers[name] = previous === undefined ? value : `${Array.isArray(previous) ? previous.join(separator) : previous}${separator}${value}`
    }
    const claims = this.headers['x-nestjx-auth-claims']
    if (claims) this.authClaims = JSON.parse(Buffer.from(claims, 'base64url').toString('utf8'))
  }

  parse(request: Request, rawBody: boolean | undefined) {
    try {
      for (const [key, value] of Object.entries(this.params)) {
        this.params[key] = decodeURIComponent(value)
      }
    } catch {
      throw new BadRequestException('Invalid route parameter encoding')
    }
    if (rawBody === undefined) return
    const { body } = request
    if (rawBody) this.rawBody = body
    const contentTypeHeader = this.headers['content-type']
    const contentType = Array.isArray(contentTypeHeader) ? contentTypeHeader.join(', ') : contentTypeHeader ?? ''
    const type = contentType.split(';', 1)[0]?.trim().toLowerCase()
    if (type === 'multipart/form-data' && this.multipart) {
      const boundary = /(?:^|;)\s*boundary=(?:"([^"]+)"|([^;\s]+))/i.exec(contentType)
      const marker = boundary?.[1] ?? boundary?.[2]
      if (!marker || marker.length > 70) throw new BadRequestException('Invalid multipart boundary')
      this.body = parseMultipart(body, marker, this.multipart, this)
    } else if (!body.length) {
      return
    } else if (type === 'application/json' || type?.endsWith('+json')) {
      try {
        this.body = JSON.parse(body.toString())
      } catch {
        throw new BadRequestException('Invalid JSON body')
      }
    } else if (type === 'application/x-www-form-urlencoded') {
      this.body = parse(body.toString())
    } else {
      this.body = type?.startsWith('text/') ? body.toString() : body
    }
  }
}

export interface MultipartOptions {
  maxFileSize: number
  maxFiles: number
  maxFields: number
  maxFieldSize: number
}

export interface UploadedFile {
  fieldname: string
  originalname: string
  encoding: string
  mimetype: string
  size: number
  buffer: Buffer
}

function parseMultipart(body: Buffer, boundary: string, limits: MultipartOptions, request: RustRequest) {
  const delimiter = Buffer.from(`--${boundary}`)
  const separator = Buffer.from('\r\n\r\n')
  const bodyMarker = Buffer.from(`\r\n--${boundary}`)
  const fields: Record<string, string | string[]> = Object.create(null)
  const files: UploadedFile[] = []
  let fieldCount = 0
  let offset = 0
  if (!body.subarray(0, delimiter.length).equals(delimiter)) {
    throw new BadRequestException('Malformed multipart body')
  }
  offset = delimiter.length
  while (offset < body.length) {
    if (body.subarray(offset, offset + 2).toString() === '--') {
      offset += 2
      if (offset !== body.length && body.subarray(offset).toString() !== '\r\n') {
        throw new BadRequestException('Malformed multipart ending')
      }
      request.files = files
      if (files[0]) request.file = files[0]
      return fields
    }
    if (!body.subarray(offset, offset + 2).equals(Buffer.from('\r\n'))) {
      throw new BadRequestException('Malformed multipart delimiter')
    }
    offset += 2
    const headerEnd = body.indexOf(separator, offset)
    if (headerEnd < 0) throw new BadRequestException('Malformed multipart headers')
    const rawHeaders = body.subarray(offset, headerEnd).toString('latin1')
    const disposition = /^content-disposition:\s*form-data;\s*name="([^"]+)"(?:;\s*filename="([^"]*)")?\s*$/im.exec(rawHeaders)
    if (!disposition?.[1]) throw new BadRequestException('Invalid multipart content-disposition')
    const fieldName = disposition[1]
    const filename = disposition[2]
    const typeHeader = /^content-type:\s*([^\r\n]+)\s*$/im.exec(rawHeaders)?.[1]?.trim() ?? 'text/plain'
    const start = headerEnd + separator.length
    let end = body.indexOf(bodyMarker, start)
    while (end >= 0) {
      const suffix = body.subarray(end + bodyMarker.length, end + bodyMarker.length + 2)
      if (suffix.equals(Buffer.from('\r\n')) || suffix.equals(Buffer.from('--'))) break
      end = body.indexOf(bodyMarker, end + 1)
    }
    if (end < 0) throw new BadRequestException('Malformed multipart part')
    const size = end - start
    if (filename !== undefined) {
      if (files.length >= limits.maxFiles) throw new PayloadTooLargeException('Too many uploaded files')
      if (size > limits.maxFileSize) throw new PayloadTooLargeException('Uploaded file is too large')
      files.push({
        fieldname: fieldName,
        originalname: filename,
        encoding: '7bit',
        mimetype: typeHeader,
        size,
        buffer: Buffer.from(body.subarray(start, end)),
      })
    } else {
      fieldCount += 1
      if (fieldCount > limits.maxFields) throw new PayloadTooLargeException('Too many multipart fields')
      if (size > limits.maxFieldSize) throw new PayloadTooLargeException('Multipart field is too large')
      const value = body.subarray(start, end).toString('utf8')
      const previous = fields[fieldName]
      fields[fieldName] = previous === undefined ? value : Array.isArray(previous) ? [...previous, value] : [previous, value]
    }
    offset = end + bodyMarker.length
  }
  throw new BadRequestException('Incomplete multipart body')
}

interface PendingWrite {
  buf: Buffer
  cb?: ((error?: Error | null) => void) | undefined
}

class StreamSession {
  readonly pendingQueue: PendingWrite[] = []
  pumping = false
  needDrain = false
  ending = false
  finished = false

  constructor(
    private readonly owner: RustResponse,
    readonly writer: ActiveStreamWriter,
  ) {}

  write(buf: Buffer, cb?: (error?: Error | null) => void): boolean {
    if (this.pendingQueue.length === 0 && !this.pumping) {
      const result = this.writer.tryWrite(buf)
      if (result === 0) {
        if (cb) queueMicrotask(() => cb(null))
        return true
      }
      if (result === 2) {
        const err = new Error('Stream closed')
        if (cb) queueMicrotask(() => cb(err))
        this.owner.destroy()
        return false
      }
    }
    this.pendingQueue.push({ buf, cb })
    this.needDrain = true
    void this.pump()
    return false
  }

  private async pump() {
    if (this.pumping) return
    this.pumping = true
    try {
      while (this.pendingQueue.length > 0 && !this.owner.destroyed) {
        const ready = await this.writer.ready()
        if (!ready || this.owner.destroyed) {
          this.failPending(new Error('Stream closed'))
          this.owner.destroy()
          return
        }
        while (this.pendingQueue.length > 0 && !this.owner.destroyed) {
          const head = this.pendingQueue[0]
          if (!head) break
          const result = this.writer.tryWrite(head.buf)
          if (result === 0) {
            this.pendingQueue.shift()
            head.cb?.(null)
          } else if (result === 1) {
            break
          } else {
            this.failPending(new Error('Stream closed'))
            this.owner.destroy()
            return
          }
        }
      }
      if (this.owner.destroyed) return
      if (this.needDrain) {
        this.needDrain = false
        this.owner.emit('drain')
      }
      if (this.ending && !this.finished) {
        this.finishStream()
      }
    } finally {
      this.pumping = false
    }
  }

  finishStream() {
    if (this.finished) return
    this.finished = true
    this.needDrain = false
    this.writer.end()
    this.owner.emit('finish')
    this.owner.emit('close')
  }

  abort(err?: Error) {
    this.failPending(err ?? new Error('Stream aborted'))
    if (!this.finished) {
      this.finished = true
      this.writer.abort()
    }
  }

  private failPending(err: Error) {
    while (this.pendingQueue.length > 0) {
      const item = this.pendingQueue.shift()
      item?.cb?.(err)
    }
  }
}

function createInMemoryWriter(
  status: number,
  headers: Header[],
  resolve: (value: Response | undefined) => void,
): ActiveStreamWriter {
  const chunks: Buffer[] = []
  let closed = false
  return {
    id: 0,
    get closed() {
      return closed
    },
    tryWrite(chunk) {
      if (closed) return 2
      chunks.push(Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk))
      return 0
    },
    async ready() {
      return !closed
    },
    end() {
      if (closed) return
      closed = true
      resolve({ status, headers, body: Buffer.concat(chunks) })
    },
    abort() {
      if (closed) return
      closed = true
      resolve(undefined)
    },
  }
}

const FRAMING_HEADER_SET = new Set([
  'content-length',
  'transfer-encoding',
  'connection',
  'upgrade',
  'trailer',
])

export class RustResponse {
  private readonly headers = new Map<string, string[]>()
  private readonly result = Promise.withResolvers<Response | undefined>()
  readonly finished = this.result.promise
  statusCode = 200
  headersSent = false
  private ended = false
  private isDestroyed = false
  private streamContentLength?: number | undefined
  private stream?: StreamSession | undefined
  private emitter?: EventEmitter | undefined
  private headOnly = false

  constructor(
    private readonly control?: ResponseControl,
    private readonly requestMethod = 'GET',
  ) {}

  get writableEnded() {
    return this.ended
  }

  get destroyed() {
    return this.isDestroyed
  }

  get writable() {
    return !this.ended && !this.isDestroyed
  }

  get writableFinished() {
    return this.stream ? this.stream.finished : this.ended
  }

  get writableNeedDrain() {
    return this.stream?.needDrain ?? false
  }

  private assertOpen() {
    if (this.headersSent) throw new Error('Response already sent')
  }

  private ensureEmitter() {
    if (!this.emitter) this.emitter = new EventEmitter()
    return this.emitter
  }

  on(event: string, listener: (...args: unknown[]) => void) {
    this.ensureEmitter().on(event, listener)
    return this
  }

  once(event: string, listener: (...args: unknown[]) => void) {
    this.ensureEmitter().once(event, listener)
    return this
  }

  off(event: string, listener: (...args: unknown[]) => void) {
    this.emitter?.off(event, listener)
    return this
  }

  removeListener(event: string, listener: (...args: unknown[]) => void) {
    this.emitter?.removeListener(event, listener)
    return this
  }

  removeAllListeners(event?: string) {
    this.emitter?.removeAllListeners(event)
    return this
  }

  emit(event: string, ...args: unknown[]) {
    return this.emitter ? this.emitter.emit(event, ...args) : false
  }

  listenerCount(event: string) {
    return this.emitter ? this.emitter.listenerCount(event) : 0
  }

  status(code: number) {
    this.assertOpen()
    if (!Number.isInteger(code) || code < 200 || code > 599) {
      throw new RangeError('Invalid final HTTP status')
    }
    this.statusCode = code
    return this
  }

  getHeader(name: string) {
    const values = this.headers.get(name.toLowerCase())
    return values?.length === 1 ? values[0] : values
  }

  getHeaders(): Record<string, string | string[]> {
    const out: Record<string, string | string[]> = Object.create(null)
    for (const [name, values] of this.headers) {
      const first = values[0]
      if (first !== undefined) {
        out[name] = values.length === 1 ? first : [...values]
      }
    }
    return out
  }

  setHeader(name: string, value: string | string[]) {
    this.assertOpen()
    validateHeaderName(name)
    const key = name.toLowerCase()
    if (FRAMING_HEADER_SET.has(key)) {
      throw new Error('HTTP framing is managed by Hyper')
    }
    const values = Array.isArray(value) ? [...value] : [value]
    for (const item of values) validateHeaderValue(name, item)
    this.headers.set(key, values)
    return this
  }

  type(contentType: string) {
    return this.setHeader('content-type', contentType)
  }

  appendHeader(name: string, value: string) {
    return this.setHeader(name, [...(this.headers.get(name.toLowerCase()) ?? []), value])
  }

  removeHeader(name: string) {
    this.assertOpen()
    this.headers.delete(name.toLowerCase())
  }

  setStreamContentLength(length: number | undefined) {
    this.assertOpen()
    if (length !== undefined && (!Number.isSafeInteger(length) || length < 0)) {
      throw new RangeError('Invalid stream content length')
    }
    this.streamContentLength = length
  }

  private collectHeaders(): Header[] {
    const headers: Header[] = []
    for (const [name, values] of this.headers) {
      for (const value of values) headers.push({ name, value })
    }
    return headers
  }

  writeHead(
    statusCode: number,
    statusMessageOrHeaders?:
      | string
      | Record<string, string | string[] | number | undefined>,
    headersArg?: Record<string, string | string[] | number | undefined>,
  ): this {
    this.assertOpen()
    this.status(statusCode)
    const headerObject =
      typeof statusMessageOrHeaders === 'string' ? headersArg : statusMessageOrHeaders
    if (headerObject && typeof headerObject === 'object') {
      for (const [name, raw] of Object.entries(headerObject)) {
        if (raw === undefined) continue
        const key = name.toLowerCase()
        // Hyper owns hop-by-hop connection management (and SseStream emits Connection: keep-alive on HTTP/1.1).
        if (key === 'connection') continue
        const value = Array.isArray(raw) ? raw.map(String) : String(raw)
        this.setHeader(name, value)
      }
    }
    this.flushHeaders()
    return this
  }

  flushHeaders() {
    if (this.headersSent || this.isDestroyed) return
    if (this.requestMethod === 'HEAD') {
      this.headOnly = true
      this.headersSent = true
      return
    }
    this.ensureStreamStarted()
  }

  private ensureStreamStarted(): StreamSession | undefined {
    if (this.stream) return this.stream
    if (this.headersSent || this.isDestroyed) return undefined
    const headers = this.collectHeaders()
    if (!this.control) {
      const writer = createInMemoryWriter(this.statusCode, headers, this.result.resolve)
      this.headersSent = true
      this.stream = new StreamSession(this, writer)
      return this.stream
    }
    const writer = this.control.startStream(
      this.statusCode,
      headers,
      this.streamContentLength,
      () => this.handleNativeDisconnect(),
    )
    this.headersSent = true
    this.result.resolve(undefined)
    if (!writer) {
      this.destroy()
      return undefined
    }
    this.stream = new StreamSession(this, writer)
    return this.stream
  }

  private handleNativeDisconnect() {
    if (this.isDestroyed) return
    this.isDestroyed = true
    this.ended = true
    this.stream?.abort(new Error('Client disconnected'))
    this.emit('close')
  }

  write(
    chunk: string | Uint8Array,
    encodingOrCb?: BufferEncoding | ((error?: Error | null) => void),
    cbArg?: (error?: Error | null) => void,
  ): boolean {
    const encoding = typeof encodingOrCb === 'string' ? encodingOrCb : 'utf8'
    const cb = typeof encodingOrCb === 'function' ? encodingOrCb : cbArg
    if (this.isDestroyed || this.ended) {
      if (cb) queueMicrotask(() => cb(new Error('Write after end')))
      return false
    }
    if (this.headOnly) {
      if (cb) queueMicrotask(() => cb(null))
      return true
    }
    const session = this.ensureStreamStarted()
    if (!session) {
      if (cb) queueMicrotask(() => cb(new Error('Stream closed')))
      return false
    }
    const buf = Buffer.isBuffer(chunk)
      ? chunk
      : typeof chunk === 'string'
        ? Buffer.from(chunk, encoding)
        : Buffer.from(chunk)
    return session.write(buf, cb)
  }

  send(body?: unknown): this {
    this.assertOpen()
    if (body instanceof StreamableFile) {
      return this.sendStreamableFile(body)
    }
    if (body instanceof Error && this.statusCode >= 400) {
      body = { statusCode: this.statusCode, message: STATUS_CODES[this.statusCode] ?? 'Error' }
    }
    let bytes: Buffer | undefined
    if (body != null && ![204, 205, 304].includes(this.statusCode)) {
      let type: string
      if (body instanceof Uint8Array) {
        type = 'application/octet-stream'
        bytes = Buffer.isBuffer(body) ? body : Buffer.from(body)
      } else if (typeof body === 'object') {
        type = 'application/json; charset=utf-8'
        bytes = Buffer.from(JSON.stringify(body))
      } else {
        type = 'text/plain; charset=utf-8'
        bytes = Buffer.from(String(body))
      }
      if (!this.headers.has('content-type')) this.setHeader('content-type', type)
    }
    const headers = this.collectHeaders()
    this.headersSent = true
    this.ended = true
    this.result.resolve({ status: this.statusCode, headers, body: bytes ?? Buffer.alloc(0) })
    return this
  }

  sendStreamableFile(file: StreamableFile): this {
    this.assertOpen()
    const stream = file.getStream()
    if (stream.errored) {
      this.handleStreamableError(file, stream.errored)
      return this
    }
    if (stream.destroyed && !stream.readableEnded) {
      const premature = Object.assign(new Error('Premature close'), {
        code: 'ERR_STREAM_PREMATURE_CLOSE',
      })
      this.handleStreamableError(file, premature)
      return this
    }
    if ([204, 205, 304].includes(this.statusCode)) {
      stream.destroy()
      return this.send(undefined)
    }
    const meta = file.getHeaders()
    if (meta.type !== undefined && this.getHeader('content-type') === undefined) {
      this.setHeader('content-type', meta.type)
    }
    if (meta.disposition !== undefined && this.getHeader('content-disposition') === undefined) {
      this.setHeader('content-disposition', meta.disposition)
    }
    if (meta.length !== undefined) {
      this.setStreamContentLength(meta.length)
    }
    if (this.requestMethod === 'HEAD') {
      const finishHead = () => {
        if (!stream.destroyed) stream.destroy()
        if (this.headersSent || this.isDestroyed) return
        if (this.streamContentLength !== undefined && this.control) {
          const writer = this.control.startStream(
            this.statusCode,
            this.collectHeaders(),
            this.streamContentLength,
          )
          this.headersSent = true
          this.ended = true
          writer?.end()
          this.result.resolve(undefined)
        } else {
          this.send(undefined)
        }
      }
      if (stream.readableEnded) {
        finishHead()
      } else {
        stream.once('error', (err) => this.handleStreamableError(file, err))
        stream.once('readable', finishHead).once('end', finishHead)
      }
      return this
    }

    let cleaned = false
    const cleanup = () => {
      if (cleaned) return
      cleaned = true
      stream.off('data', onData)
      stream.off('end', onEnd)
      stream.off('error', onError)
      this.off('drain', onDrain)
      this.off('close', onClose)
    }
    const onData = (chunk: unknown) => {
      if (this.isDestroyed || this.ended) {
        cleanup()
        if (!stream.destroyed) stream.destroy()
        return
      }
      const bytes = Buffer.isBuffer(chunk)
        ? chunk
        : typeof chunk === 'string'
          ? Buffer.from(chunk)
          : chunk instanceof Uint8Array
            ? Buffer.from(chunk.buffer, chunk.byteOffset, chunk.byteLength)
            : Buffer.from(String(chunk))
      if (!this.write(bytes)) {
        stream.pause()
      }
    }
    const onDrain = () => {
      if (!this.isDestroyed && !stream.destroyed && !stream.readableEnded) {
        stream.resume()
      }
    }
    const onEnd = () => {
      cleanup()
      if (!this.isDestroyed && !this.ended) {
        this.end()
      }
    }
    const onClose = () => {
      cleanup()
      if (!stream.readableEnded && !stream.destroyed) {
        stream.destroy()
      }
    }
    const onError = (err: unknown) => {
      cleanup()
      this.handleStreamableError(file, err)
    }
    stream.on('data', onData)
    stream.once('end', onEnd)
    stream.once('error', onError)
    this.on('drain', onDrain)
    this.once('close', onClose)
    return this
  }

  private handleStreamableError(file: StreamableFile, err: unknown) {
    const res = this
    const handlerResponse = {
      get destroyed() {
        return res.isDestroyed
      },
      get headersSent() {
        return res.headersSent
      },
      get statusCode() {
        return res.statusCode
      },
      set statusCode(code: number) {
        res.statusCode = code
      },
      send(body: unknown) {
        res.setHeader('content-type', 'text/plain; charset=utf-8')
        res.send(body)
      },
      end() {
        res.end()
      },
      destroy() {
        res.destroy()
      },
    }
    try {
      const result = file.errorHandler(
        err as Error,
        handlerResponse as unknown as Parameters<StreamableFile['errorHandler']>[1],
      ) as unknown
      if (result && typeof (result as PromiseLike<unknown>).then === 'function') {
        void (result as Promise<unknown>).catch(() => {
          if (!this.isDestroyed) this.destroy()
        })
      }
    } catch {
      if (!this.isDestroyed) this.destroy()
    }
  }

  end(
    chunkOrCb?: string | Uint8Array | (() => void),
    encodingOrCb?: BufferEncoding | (() => void),
    cbArg?: () => void,
  ): this {
    const cb =
      typeof chunkOrCb === 'function'
        ? chunkOrCb
        : typeof encodingOrCb === 'function'
          ? encodingOrCb
          : cbArg
    const chunk = typeof chunkOrCb === 'function' ? undefined : chunkOrCb
    const encoding = typeof encodingOrCb === 'string' ? encodingOrCb : undefined

    if (this.isDestroyed) return this
    if (this.headOnly) {
      if (!this.ended) {
        this.ended = true
        if (this.control) {
          this.headersSent = false
          this.send(undefined)
        } else {
          this.result.resolve({ status: this.statusCode, headers: this.collectHeaders(), body: Buffer.alloc(0) })
        }
        this.emit('finish')
        this.emit('close')
      }
      if (cb) queueMicrotask(cb)
      return this
    }
    if (!this.stream && !this.headersSent) {
      this.send(chunk)
      if (cb) queueMicrotask(cb)
      return this
    }
    if (this.ended) {
      if (cb) queueMicrotask(cb)
      return this
    }
    if (chunk !== undefined && chunk !== null) {
      this.write(chunk, encoding)
    }
    this.ended = true
    if (this.stream) {
      if (this.stream.finished) {
        if (cb) queueMicrotask(cb)
      } else {
        if (cb) this.once('finish', cb)
        if (this.stream.pendingQueue.length === 0 && !this.stream.pumping) {
          this.stream.finishStream()
        } else {
          this.stream.ending = true
        }
      }
    }
    return this
  }

  destroy(error?: Error): this {
    if (this.isDestroyed) return this
    this.isDestroyed = true
    this.ended = true
    if (this.stream) {
      this.stream.abort(error)
    } else if (!this.headersSent) {
      this.headersSent = true
      this.result.resolve(undefined)
    }
    if (error && this.emitter && this.emitter.listenerCount('error') > 0) {
      this.emit('error', error)
    }
    this.emit('close')
    return this
  }

  closeGracefully() {
    if (this.isDestroyed || this.ended) return
    // Notify NestJS SSE close watchers first so RxJS tears down and flushes clean EOF.
    this.emit('close')
    if (!this.isDestroyed && !this.ended) {
      this.destroy()
    }
  }
}

export interface PrometheusOptions {
  prefix?: string
}

const PROMETHEUS_PREFIX_RE = /^[a-zA-Z_:][a-zA-Z0-9_:]*$/

export const EMPTY_METRICS: RuntimeMetrics = {
  connections: 0,
  requests: 0,
  active: 0,
  callbacks: 0,
  rejected: 0,
  timedOut: 0,
  failed: 0,
  activeConnections: 0,
  activeRequests: 0,
  activeStreams: 0,
  totalRequests: 0,
  totalResponses2xx: 0,
  totalResponses3xx: 0,
  totalResponses4xx: 0,
  totalResponses5xx: 0,
  totalErrors: 0,
  totalTimeouts: 0,
  totalRejectedOverload: 0,
  totalStreamDisconnects: 0,
  requestDurationCount: 0,
  requestDurationSumSeconds: 0,
  requestDurationBuckets: [],
}

export function formatPrometheusMetrics(
  metrics: RuntimeMetrics,
  options: PrometheusOptions = {},
): string {
  const prefix = options.prefix ?? 'nestjx_http_'
  if (!PROMETHEUS_PREFIX_RE.test(prefix)) {
    throw new TypeError(`Invalid Prometheus metric prefix: "${prefix}"`)
  }
  const lines = [
    `# HELP ${prefix}active_connections Currently open TCP connections`,
    `# TYPE ${prefix}active_connections gauge`,
    `${prefix}active_connections ${metrics.activeConnections}`,
    `# HELP ${prefix}active_requests Currently active HTTP requests`,
    `# TYPE ${prefix}active_requests gauge`,
    `${prefix}active_requests ${metrics.activeRequests}`,
    `# HELP ${prefix}active_streams Currently open streaming HTTP responses`,
    `# TYPE ${prefix}active_streams gauge`,
    `${prefix}active_streams ${metrics.activeStreams}`,
    `# HELP ${prefix}active_callbacks Currently held JavaScript callback permits`,
    `# TYPE ${prefix}active_callbacks gauge`,
    `${prefix}active_callbacks ${metrics.callbacks}`,
    `# HELP ${prefix}requests_total Total HTTP requests received`,
    `# TYPE ${prefix}requests_total counter`,
    `${prefix}requests_total ${metrics.totalRequests}`,
    `# HELP ${prefix}responses_total Total HTTP responses sent by status class`,
    `# TYPE ${prefix}responses_total counter`,
    `${prefix}responses_total{status="2xx"} ${metrics.totalResponses2xx}`,
    `${prefix}responses_total{status="3xx"} ${metrics.totalResponses3xx}`,
    `${prefix}responses_total{status="4xx"} ${metrics.totalResponses4xx}`,
    `${prefix}responses_total{status="5xx"} ${metrics.totalResponses5xx}`,
    `# HELP ${prefix}errors_total Total native dispatch and stream errors`,
    `# TYPE ${prefix}errors_total counter`,
    `${prefix}errors_total ${metrics.totalErrors}`,
    `# HELP ${prefix}timeouts_total Total requests timed out`,
    `# TYPE ${prefix}timeouts_total counter`,
    `${prefix}timeouts_total ${metrics.totalTimeouts}`,
    `# HELP ${prefix}rejected_total Total requests rejected natively before dispatch`,
    `# TYPE ${prefix}rejected_total counter`,
    `${prefix}rejected_total ${metrics.rejected}`,
    `# HELP ${prefix}rejected_overload_total Total requests rejected with 503 overload`,
    `# TYPE ${prefix}rejected_overload_total counter`,
    `${prefix}rejected_overload_total ${metrics.totalRejectedOverload}`,
    `# HELP ${prefix}stream_disconnects_total Total active streams terminated by client disconnect`,
    `# TYPE ${prefix}stream_disconnects_total counter`,
    `${prefix}stream_disconnects_total ${metrics.totalStreamDisconnects}`,
  ]
  if (metrics.edgeShortCircuits) {
    const name = `${options.prefix ?? 'nestjx_'}edge_short_circuit_total`
    lines.push(`# TYPE ${name} counter`)
    for (const [layer, count] of Object.entries(metrics.edgeShortCircuits)) {
      lines.push(`${name}{layer=${JSON.stringify(layer)}} ${count}`)
    }
  }
  if (metrics.requestDurationBuckets.length > 0) {
    lines.push(
      `# HELP ${prefix}request_duration_seconds HTTP request processing latency in seconds`,
      `# TYPE ${prefix}request_duration_seconds histogram`,
    )
    for (const bucket of metrics.requestDurationBuckets) {
      lines.push(`${prefix}request_duration_seconds_bucket{le="${bucket.le}"} ${bucket.count}`)
    }
    lines.push(
      `${prefix}request_duration_seconds_bucket{le="+Inf"} ${metrics.requestDurationCount}`,
      `${prefix}request_duration_seconds_sum ${metrics.requestDurationSumSeconds}`,
      `${prefix}request_duration_seconds_count ${metrics.requestDurationCount}`,
    )
  }
  return `${lines.join('\n')}\n`
}
