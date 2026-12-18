import assert from 'node:assert/strict'
import { fork } from 'node:child_process'
import { once } from 'node:events'
import { mkdirSync } from 'node:fs'
import { measure, scenarios } from './load.mjs'

const dir = 'benchmarks/dist/profiles'
mkdirSync(dir, { recursive: true })
for (const scenario of scenarios) {
  if (!['/json', '/echo', '/exception', '/items/42'].includes(scenario.path)) continue
  const name = scenario.path.slice(1).replace('/', '-')
  const child = fork(new URL('../nestjx/main.mjs', import.meta.url), [], {
    env: { ...process.env, NODE_ENV: 'production' },
    execArgv: ['--cpu-prof', `--cpu-prof-dir=${dir}`, `--cpu-prof-name=${name}.cpuprofile`],
  })
  const exited = once(child, 'exit')
  try {
    const [port] = await once(child, 'message', { signal: AbortSignal.timeout(10000) })
    await measure(Number(port), scenario, 64, 3)
    const row = await measure(Number(port), scenario, 64, 10)
    assert(row.success && !row.errors && !row.timeouts)
    console.log(name, row.rps)
  } finally {
    if (child.connected) child.disconnect()
    const [code] = await exited
    assert.equal(code, 0)
  }
}
