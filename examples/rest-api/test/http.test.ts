import { NestFactory } from '@nestjs/core'
import { RustAdapter } from '@nestjx/platform-rust'
import { afterAll, beforeAll, expect, it } from 'vitest'
import { AppModule } from '../src/app.module.js'

let app: Awaited<ReturnType<typeof NestFactory.create>>
let base: string

beforeAll(async () => {
  app = await NestFactory.create(AppModule, new RustAdapter(), { logger: false })
  app.setGlobalPrefix('api')
  await app.listen(0, '127.0.0.1')
  base = await app.getUrl()
})
afterAll(async () => app.close())

it('validates CRUD input and serves params, queries, status, headers and exceptions', async () => {
  const created = await fetch(`${base}/api/items`, {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name: 'NestJX' }),
  })
  expect(created.status).toBe(201)
  expect(created.headers.get('x-resource-type')).toBe('item')
  const item = await created.json() as { id: number; name: string }
  const url = `${base}/api/items/${item.id}`
  expect(await (await fetch(url)).json()).toEqual(item)
  expect(await (await fetch(`${base}/api/items?search=nest`)).json()).toEqual([item])
  expect(await (await fetch(`${base}/api/items?search=missing`)).json()).toEqual([])
  expect((await fetch(`${base}/api/items?search=a&search=b`)).status).toBe(400)
  const invalid = await fetch(`${base}/api/items`, {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name: '', extra: true }),
  })
  expect(invalid.status).toBe(400)
  const put = (name: string) => fetch(url, {
    method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name }),
  })
  expect((await put('')).status).toBe(400)
  expect((await put('updated')).status).toBe(200)
  expect(await (await fetch(url)).json()).toEqual({ ...item, name: 'updated' })
  expect((await fetch(url, { method: 'DELETE' })).status).toBe(204)
  const missing = await fetch(url)
  expect(missing.status).toBe(404)
  expect(await missing.json()).toMatchObject({ message: 'Item not found' })
})
