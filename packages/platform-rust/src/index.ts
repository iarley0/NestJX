import { EventEmitter } from 'node:events'
import { Server as TlsServer } from 'node:tls'
import type { AddressInfo } from 'node:net'
import { readFileSync, readdirSync } from 'node:fs'
import { extname, join, relative, resolve, sep } from 'node:path'
import { type CorsOptions, type NestApplicationOptions, RequestMethod, SetMetadata } from '@nestjs/common'
import { type RequestHandler, SSE_METADATA } from '@nestjs/common/internal'
import { AbstractHttpAdapter } from '@nestjs/core'
import { LegacyRouteConverter } from '@nestjs/core/internal'
import cors from 'cors'
import { pathToRegexp } from 'path-to-regexp'
import {
  createServer,
  transportOptions,
  type EdgeOptions,
  type EdgeRoute,
  type MetricsOptions,
  type CompressionOptions,
  type Request,
  type RequestIdOptions,
  type ResponseControl,
  type RunningServer,
  type RuntimeMetrics,
  type TransportOptions,
} from '@nestjx/native'
import {
  EMPTY_METRICS,
  formatPrometheusMetrics,
  type PrometheusOptions,
  RustRequest,
  RustResponse,
  type MultipartOptions,
  type UploadedFile,
} from './http.js'

export {
  formatPrometheusMetrics,
  type EdgeOptions,
  type EdgeRoute,
  type MetricsOptions,
  type CompressionOptions,
  type PrometheusOptions,
  type MultipartOptions,
  type UploadedFile,
  type RequestIdOptions,
  RustRequest,
  RustResponse,
  type RuntimeMetrics,
}

const EDGE_METADATA = Symbol('nestjx:edge')

/** Apply to a route method. Only enable caching for public, representation-invariant responses. */
export const Edge = (policy: EdgeRoute): MethodDecorator => SetMetadata(EDGE_METADATA, policy)

export interface RustAdapterOptions extends TransportOptions {
  maxConnections?: number
  maxConcurrentRequests?: number
  requestTimeout?: number
  shutdownTimeout?: number
  maxBodySize?: number
  streamChannelCapacity?: number
  compression?: boolean | CompressionOptions
  multipart?: MultipartOptions
}

type Handler = RequestHandler<RustRequest, RustResponse>
type Middleware = (req: RustRequest, res: RustResponse, next: (error?: unknown) => void) => unknown
type ErrorHandler = (error: unknown, ...args: Parameters<Handler>) => unknown
type ListenCallback = (error?: Error) => void

function unsupported(feature: string): never {
  throw new Error(`RustAdapter does not support ${feature}`)
}

function serverHandle(events: EventEmitter, address: () => AddressInfo | null, secure: boolean) {
  // Nest probes these members while binding and resolving app.listen().
  return new Proxy(
    {
      address,
      once(event: string, listener: ListenCallback) {
        if (event !== 'error') unsupported(`server event "${event}"`)
        events.once(event, listener)
      },
      removeListener(event: string, listener: ListenCallback) {
        if (event !== 'error') unsupported(`server event "${event}"`)
        events.removeListener(event, listener)
      },
    },
    {
      // Nest selects the scheme for app.getUrl() with instanceof tls.Server.
      getPrototypeOf(target) {
        return secure ? TlsServer.prototype : Reflect.getPrototypeOf(target)
      },
      get(target, key, receiver) {
        if (typeof key === 'string' && key !== 'then' && !(key in target)) {
          unsupported(`net.Server.${key}. Use app.listen(), app.getUrl() and app.close()`)
        }
        return Reflect.get(target, key, receiver)
      },
    },
  )
}

const methods = Object.values(RequestMethod).filter(
  (value): value is string => typeof value === 'string' && value !== 'ALL',
)

function routeShape(path: string) {
  return path.replace(/\{\w+\}/g, '{}')
}

export class RustAdapter extends AbstractHttpAdapter<
  ReturnType<typeof serverHandle>,
  RustRequest,
  RustResponse
> {
  private readonly middleware: { path: RegExp; handle: Middleware }[] = []
  private readonly routes = new Map<string, Map<string, Handler>>()
  private readonly sseRoutes = new Set<string>()
  private readonly activeSseResponses = new Set<RustResponse>()
  private readonly events = new EventEmitter()
  private starting: Promise<RunningServer> | undefined
  private running: RunningServer | undefined
  private rawBody: boolean | undefined
  private notFound?: Handler
  private onError?: ErrorHandler
  private readonly limits: RustAdapterOptions

  constructor(limits: RustAdapterOptions = {}) {
    super()
    if (!limits || typeof limits !== 'object' || Array.isArray(limits)) {
      throw new TypeError('RustAdapter options must be an object')
    }
    this.limits = { ...limits, ...transportOptions(limits) }
    for (const [name, value] of Object.entries(this.limits)) {
       if (name === 'edge' || name === 'tls' || name === 'http2' || name === 'requestId' || name === 'metrics' || name === 'compression') continue
       if (name === 'multipart') {
         const multipart = value as MultipartOptions
         if (!multipart || typeof multipart !== 'object' || Array.isArray(multipart) ||
           Object.keys(multipart).some((key) => !['maxFileSize', 'maxFiles', 'maxFields', 'maxFieldSize'].includes(key))) {
           throw new TypeError('multipart requires { maxFileSize, maxFiles, maxFields, maxFieldSize }')
         }
         for (const [key, limit] of Object.entries(multipart)) {
           if (!Number.isInteger(limit) || limit < 0 || limit > 0xffffffff) {
             throw new RangeError(`Invalid multipart.${key}`)
           }
         }
         if (Object.keys(multipart).length !== 4) {
           throw new TypeError('multipart requires maxFileSize, maxFiles, maxFields and maxFieldSize')
         }
         continue
       }
      if (
        ![
          'maxConnections',
          'maxConcurrentRequests',
          'requestTimeout',
          'shutdownTimeout',
          'maxBodySize',
          'streamChannelCapacity',
        ].includes(name)
      ) {
        throw new TypeError(`Unknown RustAdapter option: ${name}`)
      }
      const min = name === 'maxBodySize' ? 0 : 1
      if (!Number.isInteger(value) || value < min || value > 0xffffffff) {
        throw new RangeError(`Invalid RustAdapter option ${name}: expected an integer from ${min} to 4294967295`)
      }
    }
    const verbs = Object.fromEntries(
      [...methods, 'ALL'].map((method) => [
        method.toLowerCase(),
        (path: string | Handler, handler?: Handler) => {
          for (const verb of method === 'ALL' ? methods : [method]) {
            if (typeof path === 'function') this.register(verb, '/', path)
            else if (handler) this.register(verb, path, handler)
            else throw new TypeError('A route handler is required')
          }
        },
      ]),
    )
    this.setInstance(verbs)
    this.httpServer = serverHandle(this.events, () => {
      if (!this.running) return null
      const { host, port } = this.running
      return { address: host, port, family: host.includes(':') ? 'IPv6' : 'IPv4' }
    }, !!this.limits.tls)
  }

  initHttpServer(options: NestApplicationOptions) {
    if (options.httpsOptions) unsupported('Nest httpsOptions. Use new RustAdapter({ tls: { cert, key } }) instead.')
    if (options.forceCloseConnections) unsupported('forceCloseConnections')
    if (options.return503OnClosing) unsupported('return503OnClosing')
  }

  getType() {
    return 'rust'
  }
  isRouteOrderSensitive() {
    return false
  }

  normalizePath(path: string) {
    if (!path.startsWith('/') || /[{}*?+#()[\]\\]/.test(path)) {
      unsupported(`route "${path}". Use static segments and :name parameters.`)
    }
    const pattern = path.replace(/\/:([a-zA-Z_]\w*)(?=\/|$)/g, '/{$1}')
    if (pattern.includes(':')) unsupported(`route "${path}". Use whole :name segments.`)
    return pattern
  }

  private register(method: string, path: string, handler: Handler) {
    if (this.starting) throw new Error('Register routes before listening')
    const isSse = Boolean(Reflect.getMetadata(SSE_METADATA, handler))
    if (path.includes(':')) path = this.normalizePath(path)
    const routes = this.routes.get(method) ?? new Map<string, Handler>()
    if (routes.has(path)) throw new Error(`Duplicate route: ${method} ${path}`)
    routes.set(path, handler)
    this.routes.set(method, routes)
    if (isSse) this.sseRoutes.add(`${method} ${path}`)
  }

  private async bind(port: string | number, host?: string) {
    if (typeof port === 'string' && !/^\d+$/.test(port))
      unsupported('Unix sockets. Supply a TCP port.')
    const { requestTimeout, shutdownTimeout, maxBodySize, multipart: _multipart, ...options } = this.limits
    const server = createServer({
      dispatchUnmatched: true,
      ...options,
      ...(shutdownTimeout !== undefined && { shutdownTimeoutMs: shutdownTimeout }),
      ...(requestTimeout !== undefined && { requestTimeoutMs: requestTimeout }),
      ...(maxBodySize !== undefined && { maxBodyBytes: maxBodySize }),
    })
    const headPaths = new Set(Array.from(this.routes.get('HEAD')?.keys() ?? [], routeShape))
    for (const [method, routes] of this.routes) {
      for (const [path, handler] of routes) {
        const edge: EdgeRoute | undefined = Reflect.getMetadata(EDGE_METADATA, handler)
        const route = edge === undefined ? { path } : { path, edge }
        server.registerRoute({ method, ...route })
        if (method === 'GET' && !headPaths.has(routeShape(path))) {
          server.registerRoute({ method: 'HEAD', ...route })
        }
      }
    }
    server.setHandler((request, control) => this.dispatch(request, control))
    this.running = await server.listen(Number(port), host)
    return this.running
  }

  listen(port: string | number, host?: string | ListenCallback, callback?: ListenCallback) {
    if (this.starting) throw new Error('RustAdapter is already listening')
    const done = typeof host === 'function' ? host : callback
    this.starting = this.bind(port, typeof host === 'string' ? host : undefined)
    return this.starting.then(
      () => done?.(),
      (error) => {
        this.starting = undefined
        if (this.events.listenerCount('error')) this.events.emit('error', error)
        if (done) done(error)
        else throw error
      },
    )
  }

  metrics() {
    return this.running?.metrics()
  }

  getMetrics(): RuntimeMetrics {
    return this.running?.metrics() ?? EMPTY_METRICS
  }

  getPrometheusMetrics(options?: PrometheusOptions): string {
    return formatPrometheusMetrics(this.getMetrics(), options)
  }

  async close() {
    for (const res of this.activeSseResponses) {
      res.closeGracefully()
    }
    this.activeSseResponses.clear()
    const server = await this.starting
    await server?.stop()
    this.starting = undefined
    this.running = undefined
  }

  private async dispatch(input: Request, control?: ResponseControl) {
    const req = new RustRequest(input, this.limits.multipart)
    const res = new RustResponse(control, input.method)
    const isSse = this.sseRoutes.has(`${input.method} ${input.route}`)
    if (isSse) {
      this.activeSseResponses.add(res)
      res.once('close', () => this.activeSseResponses.delete(res))
    }
    const handler =
      this.routes.get(input.method)?.get(input.route) ??
      (input.method === 'HEAD' ? this.routes.get('GET')?.get(input.route) : undefined)
    const next = (error?: unknown) => {
      if (error) throw error
      if (!this.notFound) return res.status(404).end()
      return this.notFound(req, res, next)
    }
    let index = 0
    const run = async (): Promise<void> => {
      while (index < this.middleware.length) {
        const layer = this.middleware[index++]
        if (!layer?.path.test(input.path)) continue
        const { handle } = layer
        return new Promise<void>((resolve, reject) => {
          let called = false
          res.finished.then(() => resolve())
          const advance = (error?: unknown) => {
            if (called || res.headersSent) return
            called = true
            if (error) reject(error)
            // Start downstream work inside the middleware's AsyncLocalStorage context.
            else resolve(run())
          }
          Promise.resolve(handle(req, res, advance)).catch(reject)
        })
      }
      if (handler) await handler(req, res, next)
      else await next()
    }
    try {
      req.parse(input, this.rawBody)
      await run()
    } catch (error) {
      if (!this.onError) throw error
      await this.onError(error, req, res, next)
    } finally {
      if (isSse && (!res.headersSent || res.writableEnded)) {
        this.activeSseResponses.delete(res)
      }
    }
    return res.finished
  }

  registerParserMiddleware(_prefix?: string, rawBody = false) {
    this.rawBody = rawBody
  }
  setNotFoundHandler(handler: Handler) {
    this.notFound = handler
  }
  setErrorHandler(handler: ErrorHandler) {
    this.onError = handler
  }
  getRequestMethod(req: RustRequest) {
    return req.method
  }
  getRequestUrl(req: RustRequest) {
    return req.url
  }
  getRequestHostname(req: RustRequest) {
    return req.headers.host?.replace(/:\d+$/, '') ?? ''
  }

  status(res: RustResponse, code: number) {
    return res.status(code)
  }
  reply(res: RustResponse, body: unknown, code?: number) {
    if (code !== undefined) res.status(code)
    return res.send(body)
  }
  end(res: RustResponse, message?: string) {
    return res.end(message)
  }
  redirect(res: RustResponse, code: number, url: string) {
    return res.status(code).setHeader('location', url).end()
  }
  isHeadersSent(res: RustResponse) {
    return res.headersSent
  }
  getHeader(res: RustResponse, name: string) {
    return res.getHeader(name)
  }
  setHeader(res: RustResponse, name: string, value: string | string[]) {
    return res.setHeader(name, value)
  }
  appendHeader(res: RustResponse, name: string, value: string) {
    return res.appendHeader(name, value)
  }

  use(path: string | Middleware, handler?: Middleware, ...extra: unknown[]) {
    if (extra.length || (typeof path === 'function' && handler)) {
      unsupported('multiple middleware per use() call')
    }
    if (typeof path === 'function') this.mount('/', path, false)
    else if (typeof path === 'string' && handler) this.mount(path, handler, false)
    else unsupported('middleware without a handler')
    return this
  }

  private mount(path: string, handle: Middleware, end: boolean) {
    if (this.starting) throw new Error('Register middleware before listening')
    if (typeof handle !== 'function' || handle.length > 3) unsupported('error middleware')
    const pattern = LegacyRouteConverter.tryConvert(
      path.endsWith('/') ? path.slice(0, -1) || '/' : path,
    )
    const matcher =
      pattern === '/' && !end ? /^\// : pathToRegexp(pattern, { end, sensitive: true }).regexp
    this.middleware.push({ path: matcher, handle })
  }
  setOnRequestHook(): never {
    return unsupported('request hooks')
  }
  setOnResponseHook(): never {
    return unsupported('response hooks')
  }
  createMiddlewareFactory(method: RequestMethod) {
    // Nest wraps method-specific callbacks, including GET middleware on HEAD.
    return (path: string, callback: unknown) => {
      const exact = path.endsWith('$')
      this.mount(
        exact ? path.slice(0, -1) : path,
        callback as Middleware,
        exact || methods.includes(RequestMethod[method] ?? ''),
      )
    }
  }
  enableCors(options: CorsOptions = {}) {
    if (typeof options === 'function' || typeof options.origin === 'function') {
      unsupported('dynamic CORS options')
    }
    if (options.origin === false) return
    // Let Hyper frame the empty preflight response instead of cors setting Content-Length.
    const apply = cors({ ...options, preflightContinue: true })
    this.use((req, res, next) =>
      apply(req, res, (error) => {
        if (error || req.method !== 'OPTIONS' || options.preflightContinue) return next(error)
        res.status(options.optionsSuccessStatus ?? 204).end()
      }),
    )
  }
  useStaticAssets(rootPath?: string, options: { prefix?: string } = {}) {
    if (!rootPath) return unsupported('static assets without a root path')
    if (this.starting) throw new Error('Register static assets before listening')
    const root = resolve(rootPath)
    const prefix = `/${(options.prefix ?? '').replace(/^\/+|\/+$/g, '')}`.replace(/^\/$/, '')
    const contentTypes: Record<string, string> = {
      '.css': 'text/css; charset=utf-8',
      '.html': 'text/html; charset=utf-8',
      '.js': 'application/javascript; charset=utf-8',
      '.json': 'application/json; charset=utf-8',
      '.map': 'application/json; charset=utf-8',
      '.png': 'image/png',
      '.svg': 'image/svg+xml',
      '.woff': 'font/woff',
      '.woff2': 'font/woff2',
    }
    const visit = (directory: string) => {
      for (const entry of readdirSync(directory, { withFileTypes: true })) {
        const absolute = join(directory, entry.name)
        if (entry.isDirectory()) {
          visit(absolute)
        } else if (entry.isFile()) {
          const filePath = relative(root, absolute).split(sep).join('/')
          if (filePath.toLowerCase() === 'license' || filePath.toLowerCase() === 'index.html') continue
          const route = `${prefix}/${filePath}` || '/'
          const content = readFileSync(absolute)
          this.register('GET', route, (_req, res) =>
            res.setHeader('content-type', contentTypes[extname(absolute).toLowerCase()] ?? 'application/octet-stream')
              .send(content),
          )
        }
      }
    }
    visit(root)
  }
  setViewEngine(): never {
    return unsupported('view engines')
  }
  render(): never {
    return unsupported('template rendering')
  }
  applyVersionFilter(): never {
    return unsupported('non-URI versioning')
  }
}
