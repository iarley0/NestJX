import { RustAdapter } from '@nestjx/platform-rust'
import { start } from '../app.mjs'

await start(new RustAdapter({ maxBodySize: 100 * 1024, maxConcurrentRequests: 256 }))
