import { NodeAdapter } from '@nestjs/platform-node'
import { start } from '../app.mjs'

await start(new NodeAdapter())
