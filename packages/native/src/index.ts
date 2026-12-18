import { existsSync } from 'node:fs'
import { createRequire } from 'node:module'
import type { Header, NativeRequest, Options, Route, RunningServer } from '../binding.js'

export type { Header, Options, Route, RunningServer, RuntimeMetrics } from '../binding.js'

export type Request = Omit<NativeRequest, 'reply'>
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
    if (binding.BINDING_VERSION !== 1 || typeof binding.listen !== 'function') {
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

function dispatch(handler: Handler) {
  return async ({ reply, ...request }: NativeRequest) => {
    try {
      if (reply.cancelled) return reply.fail()
      const { status, headers = [], body = Buffer.alloc(0) } = await handler(request)
      if (!Number.isInteger(status) || status < 200 || status > 599 || !Buffer.isBuffer(body)) {
        throw new TypeError('Invalid native response')
      }
      reply.finish(status, headers, body)
    } catch {
      reply.fail()
    }
  }
}

export function createServer(options: Options = {}) {
  const limits = { ...options }
  for (const [key, value] of Object.entries(limits)) {
    if (key === 'dispatchUnmatched') {
      if (typeof value !== 'boolean') throw new TypeError('Invalid dispatchUnmatched')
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
      const callback = dispatch(handler)
      handler = undefined
      return native.listen(host, port, limits, routes, callback)
    },
  }
}
