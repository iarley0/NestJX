import 'reflect-metadata'
import {
  Body,
  Controller,
  Get,
  Header,
  HttpException,
  Module,
  Param,
  Post,
  UseGuards,
  ValidationPipe,
} from '@nestjs/common'
import { type AbstractHttpAdapter, NestFactory } from '@nestjs/core'
import { IsString, MinLength } from 'class-validator'
import compression from 'compression'
import fastifyCompression from '@fastify/compress'
import type { NestFastifyApplication } from '@nestjs/platform-fastify'
import { constants as zlibConstants } from 'node:zlib'

class Message {
  @IsString()
  @MinLength(1)
  message!: string
}

@Controller()
class Workload {
  @Get('text')
  @Header('Content-Type', 'text/plain; charset=utf-8')
  text() {
    return 'hello'
  }

  @Get('json')
  json() {
    return { message: 'hello' }
  }

  @Get('json-32k')
  largeJson() {
    return { payload: 'x'.repeat(32754) }
  }

  @Get('items/:id')
  item(@Param('id') id: string) {
    return { id }
  }

  @Post('echo')
  echo(@Body() body: unknown) {
    return body
  }

  @Post('validate')
  validate(@Body(new ValidationPipe({ transform: true, whitelist: true })) dto: Message) {
    return { message: dto.message }
  }

  @Get('guard')
  @UseGuards({
    canActivate: (ctx) =>
      ctx.switchToHttp().getRequest().headers.authorization === 'Bearer benchmark',
  })
  guard() {
    return { allowed: true }
  }

  @Get('exception')
  exception() {
    throw new HttpException({ error: 'expected' }, 400)
  }
}

@Module({ controllers: [Workload] })
class App {}

export async function start(adapter: AbstractHttpAdapter) {
  const app = await NestFactory.create(App, adapter, { logger: false, abortOnError: false })
  if (process.env.NESTJX_BENCH_COMPRESS === '1') {
    if (adapter.getType() === 'fastify') {
      await (app as NestFastifyApplication).register(fastifyCompression, {
        global: true,
        threshold: 1024,
        encodings: ['br', 'gzip'],
        zlibOptions: { level: 5 },
        brotliOptions: {
          params: {
            [zlibConstants.BROTLI_PARAM_MODE]: zlibConstants.BROTLI_MODE_TEXT,
            [zlibConstants.BROTLI_PARAM_QUALITY]: 5,
          },
        },
      })
    } else if (adapter.getType() !== 'rust') {
      app.use(compression({
        threshold: 1024,
        level: 5,
        brotli: {
          params: {
            [zlibConstants.BROTLI_PARAM_MODE]: zlibConstants.BROTLI_MODE_TEXT,
            [zlibConstants.BROTLI_PARAM_QUALITY]: 5,
          },
        },
      }))
    }
  }
  await app.listen(0, '127.0.0.1')
  process.once('disconnect', () => {
    void app.close().then(
      () => process.exit(0),
      (error: unknown) => {
        console.error(error)
        process.exit(1)
      },
    )
  })
  process.send?.(Number(new URL(await app.getUrl()).port))
  return app
}
