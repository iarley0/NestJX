import { NestFactory } from '@nestjs/core'
import { RustAdapter } from '@nestjx/platform-rust'
import { afterAll, beforeAll, expect, it } from 'vitest'
import { AppModule, ItemsService } from '../src/app.module.js'

let app: Awaited<ReturnType<typeof NestFactory.create>>
let base: string

beforeAll(async () => {
  app = await NestFactory.create(AppModule, new RustAdapter(), { logger: false })
  await app.listen(0, '127.0.0.1')
  base = await app.getUrl()
})
afterAll(async () => app.close())

it('boots the Nest adapter and serves health without requiring a database connection', async () => {
  expect(await (await fetch(`${base}/health`)).json()).toEqual({ status: 'ok' })
})

it.skipIf(!process.env.POSTGRES_URL)('performs live inserts and reads against PostgreSQL', async () => {
  const created = await fetch(`${base}/items`, {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name: `test-${Date.now()}` }),
  })
  expect(created.status).toBe(201)
  const item = await created.json() as { id: string; name: string }
  try {
    expect(await (await fetch(`${base}/items/${item.id}`)).json()).toEqual(item)
    expect(await (await fetch(`${base}/items`)).json()).toContainEqual(item)
  } finally {
    await app.get(ItemsService).remove(item.id)
  }
})
