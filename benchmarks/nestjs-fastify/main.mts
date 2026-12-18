import { FastifyAdapter } from '@nestjs/platform-fastify'
import { start } from '../app.mjs'

await start(new FastifyAdapter({ bodyLimit: 100 * 1024, logger: false }))
