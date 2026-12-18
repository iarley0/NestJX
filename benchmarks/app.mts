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
  await app.listen(0, '127.0.0.1')
  process.on('disconnect', async () => {
    await app.close()
  })
  process.send?.(Number(new URL(await app.getUrl()).port))
  return app
}
