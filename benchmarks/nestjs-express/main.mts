import { ExpressAdapter } from '@nestjs/platform-express'
import { start } from '../app.mjs'

await start(new ExpressAdapter())
