import assert from 'node:assert/strict'
import { setTimeout as delay } from 'node:timers/promises'
import { RustAdapter } from '@nestjx/platform-rust'
import { start } from '../../benchmarks/dist/app.mjs'
import { measure, scenarios } from '../../benchmarks/dist/scripts/load.mjs'

assert(global.gc, 'Run node --expose-gc tests/stress/soak.mjs')
const cycles = Number(process.argv[2] ?? 1)
assert(Number.isSafeInteger(cycles) && cycles > 0, 'Expected a positive cycle count')
const adapter = new RustAdapter({ requestTimeout: 500 })
let abort
let aborted = 0
adapter.use('/slow', async (req, res) => {
  if (req.url === '/slow/abort') {
    abort.abort()
    aborted++
  }
  await delay(750)
  res.send('late')
})
const app = await start(adapter)
const url = await app.getUrl()
const port = Number(new URL(url).port)
const samples = []
const loads = []
const started = performance.now()
function sample(phase) {
  const row = {
    phase,
    seconds: (performance.now() - started) / 1000,
    ...process.memoryUsage(),
    ...adapter.metrics(),
  }
  samples.push(row)
  return row
}

async function idle(phase) {
  await delay(5000)
  for (let i = 0; i < 3; i++) {
    global.gc()
    await delay(100)
  }
  const row = sample(phase)
  for (const key of ['connections', 'active', 'callbacks']) assert.equal(row[key], 0, key)
  return row
}

async function interrupt() {
  abort = new AbortController()
  await assert.rejects(fetch(`${url}/slow/abort`, { signal: abort.signal }), { name: 'AbortError' })
  const response = await fetch(`${url}/slow`, { headers: { connection: 'close' } })
  assert.equal(response.status, 504)
  await response.text()
}

try {
  const routes = scenarios.filter(({ path }) => ['/json', '/echo', '/exception'].includes(path))
  for (const route of routes) await measure(port, route, 32, 1)
  await interrupt()
  const before = await idle('baseline')
  for (let cycle = 0; cycle < cycles; cycle++) {
    for (const route of routes) {
      const timer = setInterval(() => sample(route.path), 5000)
      try {
        const [load] = await Promise.all([
          measure(port, route, 32, 60),
          (async () => {
            for (let i = 0; i < 10; i++) {
              await delay(5000)
              await interrupt()
            }
          })(),
        ])
        loads.push(load)
        assert(load.success > 0 && !load.errors && !load.timeouts)
      } finally {
        clearInterval(timer)
      }
    }
    sample('draining')
    const after = await idle('postGC')
    assert.equal(aborted, 1 + (cycle + 1) * 30)
    assert(after.timedOut >= before.timedOut + (cycle + 1) * 30)
    assert.equal(after.failed + after.rejected, 0)
    for (const key of ['external', 'arrayBuffers']) {
      assert(after[key] <= before[key] + 1024 * 1024, `${key} retained over 1 MiB`)
    }
  }
  console.log(JSON.stringify({ loads, aborted, samples }, null, 2))
} finally {
  await app.close()
}
