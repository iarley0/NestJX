import 'reflect-metadata'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from '@nestjx/platform-rust'
import { AppModule, withRequestContext } from './app.module.js'

const app = await NestFactory.create(AppModule, new RustAdapter())
app.use(withRequestContext)
app.enableShutdownHooks()
await app.listen(Number(process.env.PORT ?? 3002), '127.0.0.1')
