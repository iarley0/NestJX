import 'reflect-metadata'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from '@nestjx/platform-rust'
import { AppModule } from './app.module.js'

const app = await NestFactory.create(
  AppModule,
  new RustAdapter({
    maxConnections: 10000,
    requestTimeout: 30000,
    maxBodySize: 1048576,
  }),
)
app.enableShutdownHooks()
await app.listen(3000)
