import 'reflect-metadata'
import {
  Body,
  type CanActivate,
  Controller,
  type ExecutionContext,
  Get,
  Module,
  Post,
  UseGuards,
  ValidationPipe,
} from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { ExpressAdapter } from '@nestjs/platform-express'
import { FastifyAdapter } from '@nestjs/platform-fastify'
import { NodeAdapter } from '@nestjs/platform-node'
import { RustAdapter } from 'nestjx'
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
const encode = (part: object | string) =>
  Buffer.from(typeof part === 'string' ? part : JSON.stringify(part)).toString('base64url')
const jwtHeader = encode({ alg: 'HS256', typ: 'JWT' })
const jwtPayload = encode({ sub: 'benchmark', exp: Math.floor(Date.now() / 1000) + 86400 })
export const benchmarkJwt = `${jwtHeader}.${jwtPayload}.${createHmac('sha256', jwtSecret)
  .update(`${jwtHeader}.${jwtPayload}`).digest('base64url')}`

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
    const [header, payload, signature] = token.split('.')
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
      const claims = JSON.parse(Buffer.from(payload, 'base64url').toString()) as { exp?: number }
      return parsedHeader.alg === 'HS256' && parsedHeader.typ === 'JWT'
        && typeof claims.exp === 'number' && claims.exp > Date.now() / 1000
    } catch {
      return false
    }
  }
}

const pool = process.env.DATABASE_URL ? new Pool({ connectionString: process.env.DATABASE_URL, max: 4 }) : null

@Controller()
class Workloads {
  @Get('benchmark-metrics')
  metrics() {
    return { eventLoopP50Ms: eventLoop.percentile(50) / 1e6, eventLoopP99Ms: eventLoop.percentile(99) / 1e6 }
  }

  @Post('benchmark-metrics/reset')
  resetMetrics() {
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

@Module({ controllers: [Workloads], providers: [JwtGuard] })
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
