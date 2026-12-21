import { NestFactory } from '@nestjs/core'
import { RustAdapter } from 'nestjx'
import { afterAll, beforeAll, expect, it } from 'vitest'
import { AppModule, jwt, withRequestContext, signToken } from '../src/app.module.js'

let app: Awaited<ReturnType<typeof NestFactory.create>>
let base: string

beforeAll(async () => {
  app = await NestFactory.create(AppModule, new RustAdapter({ edge: { jwt } }), { logger: false, abortOnError: false })
  app.use(withRequestContext)
  await app.listen(0, '127.0.0.1')
  base = await app.getUrl()
})
afterAll(async () => { if (app) await app.close() })

it('allows public routes, protects private routes, applies roles and carries async request context', async () => {
  expect((await fetch(`${base}/health`)).status).toBe(200)
  expect((await fetch(`${base}/profile`)).status).toBe(401)
  const user = await fetch(`${base}/profile`, { headers: { authorization: `Bearer ${signToken('ana', ['user'])}`, 'x-request-id': 'req-123' } })
  expect(await user.json()).toEqual({ subject: 'ana', requestId: 'req-123' })
  const denied = await fetch(`${base}/admin`, { headers: { authorization: `Bearer ${signToken('ana', ['user'])}` } })
  expect(denied.status).toBe(403)
  const allowed = await fetch(`${base}/admin`, { headers: { authorization: `Bearer ${signToken('root', ['admin'])}` } })
  expect(await allowed.json()).toEqual({ secret: 'admin-only' })
})

it('rejects tampering, missing bearer scheme and trailing token segments', async () => {
  const token = signToken('ana', ['admin'])
  for (const authorization of [token, `Bearer ${token}.`, `Bearer ${token}x`, `Bearer ${token}!`]) {
    expect((await fetch(`${base}/admin`, { headers: { authorization } })).status).toBe(401)
  }
})

it('isolates concurrent request contexts', async () => {
  await Promise.all(['ana', 'bob'].map(async (subject) => {
    const response = await fetch(`${base}/profile`, {
      headers: { authorization: `Bearer ${signToken(subject, [])}`, 'x-request-id': subject },
    })
    expect(await response.json()).toEqual({ subject, requestId: subject })
  }))
})
