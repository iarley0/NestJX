import { STATUS_CODES, validateHeaderName, validateHeaderValue } from 'node:http'
import { parse } from 'node:querystring'
import { BadRequestException, StreamableFile } from '@nestjs/common'
import type { Header, Request, Response } from '@nestjx/native'

export class RustRequest {
  readonly id: string
  readonly method: string
  readonly path: string
  readonly url: string
  readonly query: ReturnType<typeof parse>
  readonly params: Record<string, string>
  readonly headers: Record<string, string> = Object.create(null)
  body: unknown
  rawBody?: Buffer

  constructor(request: Request) {
    this.id = request.id
    this.method = request.method
    this.path = request.path
    this.url = request.query ? `${request.path}?${request.query}` : request.path
    this.query = parse(request.query)
    this.params = request.params
    for (const { name, value } of request.headers) {
      const previous = this.headers[name]
      const separator = name === 'cookie' ? '; ' : ', '
      this.headers[name] = previous === undefined ? value : previous + separator + value
    }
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
    if (!body.length) return
    const type = this.headers['content-type']?.split(';', 1)[0]?.trim().toLowerCase()
    if (type === 'application/json' || type?.endsWith('+json')) {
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

export class RustResponse {
  private readonly headers = new Map<string, string[]>()
  private readonly result = Promise.withResolvers<Response>()
  readonly finished = this.result.promise
  statusCode = 200
  headersSent = false

  get writableEnded() {
    return this.headersSent
  }

  private assertOpen() {
    if (this.headersSent) throw new Error('Response already sent')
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

  setHeader(name: string, value: string | string[]) {
    this.assertOpen()
    validateHeaderName(name)
    const key = name.toLowerCase()
    if (['content-length', 'transfer-encoding', 'connection', 'upgrade', 'trailer'].includes(key)) {
      throw new Error('HTTP framing is managed by Hyper')
    }
    const values = Array.isArray(value) ? [...value] : [value]
    for (const item of values) validateHeaderValue(name, item)
    this.headers.set(key, values)
    return this
  }

  appendHeader(name: string, value: string) {
    return this.setHeader(name, [...(this.headers.get(name.toLowerCase()) ?? []), value])
  }

  removeHeader(name: string) {
    this.assertOpen()
    this.headers.delete(name.toLowerCase())
  }

  send(body?: unknown) {
    this.assertOpen()
    if (body instanceof StreamableFile) {
      body.getStream().destroy()
      throw new Error('RustAdapter does not support streaming responses. Return a Buffer.')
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
    const headers: Header[] = []
    for (const [name, values] of this.headers) {
      for (const value of values) headers.push({ name, value })
    }
    this.headersSent = true
    this.result.resolve({ status: this.statusCode, headers, body: bytes ?? Buffer.alloc(0) })
    return this
  }

  end(message?: string | Buffer) {
    return this.headersSent ? this : this.send(message)
  }
}
