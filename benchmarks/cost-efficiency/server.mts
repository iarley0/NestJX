import 'reflect-metadata'
import {
  Body,
  type CanActivate,
  Controller,
  type ExecutionContext,
  Get,
  Header,
  HttpException,
  UnauthorizedException,
  Module,
  Post,
  UseGuards,
  ValidationPipe,
} from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { ExpressAdapter } from '@nestjs/platform-express'
import { FastifyAdapter } from '@nestjs/platform-fastify'
import { NodeAdapter } from '@nestjs/platform-node'
import { Edge, RustAdapter } from 'nestjx'
import { IsInt, IsString, Min, MinLength } from 'class-validator'
import { createHmac, timingSafeEqual } from 'node:crypto'
import { monitorEventLoopDelay } from 'node:perf_hooks'
import { Pool } from 'pg'
import compression from 'compression'
import fastifyCompression from '@fastify/compress'
import type { NestFastifyApplication } from '@nestjs/platform-fastify'
import { constants as zlib } from 'node:zlib'

const jwtSecret = 'nestjx-cost-benchmark-local-secret'
const eventLoop = monitorEventLoopDelay({ resolution: 20 })
eventLoop.enable()
const edge = process.env.BENCH_EDGE === '1'
const rateLimit = { capacity: 100000, refillPerSecond: 100000 }
const ttl = 300000
let cached: { body: string; expires: number } | undefined
let hits = 0
let beforeHits = 0

function cacheHits(): number {
  return adapter instanceof RustAdapter ? (adapter.getMetrics().edgeShortCircuits?.cache ?? 0) : hits
}

function catalog() {
  return {
    page: 1,
    items: Array.from({ length: 128 }, (_, id) => ({
      id, sku: `SKU-${73045 + id * 17}`, name: `Trail shoe ${id}`, category: `footwear-${id % 8}`,
      priceCents: 4999 + 23 * id, currency: 'USD', stock: id % 37,
      tags: ['running', 'outdoor', id % 2 ? 'waterproof' : 'mesh'],
      image: `/products/${id}/primary.webp`,
    })),
  }
}

class RateGuard implements CanActivate {
  private tokens = rateLimit.capacity
  private last = performance.now()

  canActivate(context: ExecutionContext) {
    const now = performance.now()
    this.tokens = Math.min(rateLimit.capacity, this.tokens + (now - this.last) * rateLimit.refillPerSecond / 1000)
    this.last = now
    if (this.tokens < 1) throw new HttpException('Rate limited', 429)
    adapter.setHeader(context.switchToHttp().getResponse(), 'x-ratelimit-remaining', String(Math.floor(--this.tokens)))
    return true
  }
}

class InputDto {
  @IsString()
  @MinLength(1)
  name!: string

  @IsInt()
  @Min(0)
  quantity!: number
}

class JwtGuard implements CanActivate {
  canActivate(context: ExecutionContext) {
    const token = context.switchToHttp().getRequest().headers.authorization?.replace(/^Bearer /, '')
    if (!token) return false
    const [header, payload, signature, extra] = token.split('.')
    if (extra !== undefined) return false
    if (!header || !payload || !signature) return false
    const expected = createHmac('sha256', jwtSecret).update(`${header}.${payload}`).digest()
    let received: Buffer
    try {
      received = Buffer.from(signature, 'base64url')
    } catch {
      return false
    }
    if (received.length !== expected.length || !timingSafeEqual(received, expected)) return false
    try {
      const parsedHeader = JSON.parse(Buffer.from(header, 'base64url').toString()) as { alg?: string; typ?: string }
      const claims = JSON.parse(Buffer.from(payload, 'base64url').toString()) as { exp?: number; iss?: string; aud?: string }
      return parsedHeader.alg === 'HS256' && parsedHeader.typ === 'JWT'
        && claims.iss === 'benchmark' && claims.aud === 'catalog'
        && typeof claims.exp === 'number' && claims.exp > Date.now() / 1000
    } catch {
      return false
    }
  }
}

const pool = process.env.DATABASE_URL ? new Pool({ connectionString: process.env.DATABASE_URL, max: 4 }) : null

class CatalogGuard extends JwtGuard {
  override canActivate(context: ExecutionContext) {
    if (!super.canActivate(context)) throw new UnauthorizedException()
    return true
  }
}

const native = process.argv[2] === 'nestjx'
const limit = new RateGuard()
const EdgeIf = (meta: Parameters<typeof Edge>[0]): MethodDecorator =>
  edge ? Edge(meta) : () => {}

@Controller()
class EdgeWorkloads {
  @Get('catalog')
  @Edge({ auth: true })
  @UseGuards(...(native ? [] : [limit, CatalogGuard]))
  privateCatalog() { return catalog() }

  @Get('public')
  @Edge({ auth: false, cacheTtlMs: ttl })
  @UseGuards(...(native ? [] : [limit]))
  @Header('Content-Type', 'application/json')
  publicCatalog() {
    if (native) return catalog()
    const now = performance.now()
    if (cached && now < cached.expires) {
      hits++
      return cached.body
    }
    cached = { body: JSON.stringify(catalog()), expires: now + ttl }
    return cached.body
  }
}

@Controller()
class Workloads {
  @Get('json')
  json() { return { message: 'hello' } }

  @Get('benchmark-metrics')
  @EdgeIf({ auth: false })
  metrics() {
    return { ...(edge && { cacheHits: cacheHits() - beforeHits }),
      eventLoopP50Ms: eventLoop.percentile(50) / 1e6, eventLoopP99Ms: eventLoop.percentile(99) / 1e6 }
  }

  @Post('benchmark-metrics/reset')
  @EdgeIf({ auth: false })
  resetMetrics() {
    if (edge) beforeHits = cacheHits()
    eventLoop.reset()
    return { reset: true }
  }

  @Get('small')
  small() { return { ok: true, id: 1 } }

  @Get('medium')
  medium() {
    return { items: Array.from({ length: 32 }, (_, id) => ({ id, label: `item-${id}`, active: id % 2 === 0 })) }
  }

  @Post('validate')
  validate(@Body(new ValidationPipe({ transform: true, whitelist: true })) body: InputDto) {
    return { name: body.name, quantity: body.quantity }
  }

  @Get('jwt')
  @UseGuards(JwtGuard)
  jwt() { return { authenticated: true } }

  @Get('postgres')
  async postgres() {
    if (!pool) throw new Error('DATABASE_URL is required for PostgreSQL scenarios')
    const result = await pool.query('SELECT id, label FROM benchmark_items WHERE id = $1', [1])
    return result.rows[0]
  }

  @Get('authenticated-postgres')
  @UseGuards(JwtGuard)
  async authenticatedPostgres() {
    if (!pool) throw new Error('DATABASE_URL is required for PostgreSQL scenarios')
    const result = await pool.query('SELECT id, label FROM benchmark_items WHERE id = $1', [1])
    return result.rows[0]
  }

  @Get('mixed')
  @UseGuards(JwtGuard)
  async mixed() {
    if (!pool) throw new Error('DATABASE_URL is required for the mixed scenario')
    const result = await pool.query('SELECT id, label FROM benchmark_items WHERE id = $1', [1])
    return {
      ok: true,
      user: { id: 1 },
      items: Array.from({ length: 16 }, (_, id) => ({ id, quantity: 2 })),
      record: result.rows[0],
      page: { current: 1, total: 1 },
    }
  }

  @Get('compression')
  compression() {
    return { items: Array.from({ length: 128 }, (_, id) => ({ id, category: `category-${id % 8}`, description: 'benchmark payload '.repeat(8) })) }
  }
}

@Module({ controllers: edge ? [Workloads, EdgeWorkloads] : [Workloads], providers: [JwtGuard] })
class BenchmarkModule {}

const adapterName = process.argv[2]
if (!['nestjs-express', 'nestjs-fastify', 'nestjs-node', 'nestjx'].includes(adapterName ?? '')) {
  throw new Error('Usage: server.mjs <nestjs-express|nestjs-fastify|nestjs-node|nestjx>')
}
const adapter = adapterName === 'nestjs-express' ? new ExpressAdapter()
  : adapterName === 'nestjs-fastify' ? new FastifyAdapter({ logger: false })
  : adapterName === 'nestjs-node' ? new NodeAdapter()
  : new RustAdapter({
      maxBodySize: 1024 * 1024,
      maxConcurrentRequests: 128,
      ...(edge && { edge: {
        rateLimit, cache: { maxBytes: 1024 * 1024 },
        jwt: { algorithm: 'HS256', key: jwtSecret, issuer: 'benchmark', audience: 'catalog' },
      } }),
      ...(process.env.BENCH_COMPRESSION === '1' && {
        compression: { encodings: ['gzip', 'br'], threshold: 1, level: Number(process.env.BENCH_COMPRESSION_LEVEL ?? 5) },
      }),
    })
const app = await NestFactory.create(BenchmarkModule, adapter, { logger: false })
if (process.env.BENCH_COMPRESSION === '1' && adapterName !== 'nestjx') {
  const level = Number(process.env.BENCH_COMPRESSION_LEVEL ?? 5)
  if (adapterName === 'nestjs-fastify') {
    await (app as NestFastifyApplication).register(fastifyCompression, {
      global: true, threshold: 1, encodings: ['br', 'gzip'], zlibOptions: { level },
      brotliOptions: {
        params: { [zlib.BROTLI_PARAM_MODE]: zlib.BROTLI_MODE_GENERIC, [zlib.BROTLI_PARAM_QUALITY]: level },
      },
    })
  } else {
    app.use(compression({
      threshold: 1, level,
      brotli: { params: { [zlib.BROTLI_PARAM_MODE]: zlib.BROTLI_MODE_GENERIC, [zlib.BROTLI_PARAM_QUALITY]: level } },
    }))
  }
}
const port = Number(process.env.BENCH_PORT ?? 18080)
await app.listen(port, '127.0.0.1')
process.on('SIGTERM', () => { void app.close().finally(() => pool?.end().finally(() => process.exit(0))) })
