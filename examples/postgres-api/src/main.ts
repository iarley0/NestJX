import 'reflect-metadata'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from '@nestjx/platform-rust'
import { AppModule } from './app.module.js'

const app = await NestFactory.create(AppModule, new RustAdapter())
app.enableShutdownHooks()
await app.listen(Number(process.env.PORT ?? 3003), '127.0.0.1')
