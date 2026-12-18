import assert from 'node:assert/strict'
import { execFileSync, fork, spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { arch, availableParallelism, cpus, platform, release, totalmem } from 'node:os'

import { measure, scenarios, timeoutMs, workers, type Scenario } from './load.mjs'

const targets = ['nestjs-express', 'nestjs-fastify', 'nestjs-node', 'nestjx']
const settings = {
  concurrency: [16, 64, 128, 256],
  warmupSeconds: 3,
  durationSeconds: 10,
  iterations: 3,
  timeoutMs,
  workers,
}
const reference = 'target/release/examples/reference'
execFileSync('cargo', ['build', '--release', '-p', 'nestjx-http', '--example', 'reference'], {
  stdio: 'inherit',
})

async function verify(port: number, routes: Scenario[], rust: boolean) {
  const base = `http://127.0.0.1:${port}`
  for (const { path, body, authorization, expected, status } of routes) {
    const res = await fetch(base + path, {
      ...(body && { method: 'POST', body }),
      headers: {
        ...(body && { 'content-type': 'application/json' }),
        ...(authorization && { authorization }),
      },
      signal: AbortSignal.timeout(timeoutMs),
    })
    assert.equal(res.status, status, path)
    assert.equal(
      res.headers.get('content-type')?.split(';')[0],
      path === '/text' ? 'text/plain' : 'application/json',
      path,
    )
    assert.equal(await res.text(), expected, path)
  }
  if (rust) return
  const post = (body: string) =>
    fetch(`${base}/echo`, {
      method: 'POST',
      body,
      headers: { 'content-type': 'application/json' },
      signal: AbortSignal.timeout(timeoutMs),
    })
  const echo = await post(' { "value": [42, true] } ')
  assert.equal(await echo.text(), '{"value":[42,true]}')
  assert.equal((await post('{')).status, 400)
  assert.equal((await post(JSON.stringify({ data: 'x'.repeat(102400) }))).status, 413)
  assert.equal((await fetch(`${base}/guard`)).status, 403)
  assert.equal(
    (
      await fetch(`${base}/validate`, {
        method: 'POST',
        body: '{}',
        headers: { 'content-type': 'application/json' },
      })
    ).status,
    400,
  )
}

const require = createRequire(import.meta.url)
const version = (name: string) => require(`${name}/package.json`).version
const hash = (file: string) => createHash('sha256').update(readFileSync(file)).digest('hex')
const report = process.report.getReport() as { header: { glibcVersionRuntime?: string } }
const started = new Date().toISOString()
const environment = {
  started,
  oha: execFileSync('oha', ['--version'], { encoding: 'utf8' }).trim(),
  reference: hash(reference),
  adapter: hash('packages/platform-rust/dist/http.js'),
  runner: hash('benchmarks/dist/scripts/run.mjs'),
  load: hash('benchmarks/dist/scripts/load.mjs'),
  os: platform(),
  kernel: release(),
  arch: arch(),
  cpu: cpus()[0]?.model,
  parallelism: availableParallelism(),
  memoryBytes: totalmem(),
  node: process.version,
  bun: execFileSync('bun', ['--version'], { encoding: 'utf8' }).trim(),
  rust: execFileSync('rustc', ['--version'], { encoding: 'utf8' }).trim(),
  nest: version('@nestjs/core'),
  express: version('@nestjs/platform-express'),
  fastify: version('@nestjs/platform-fastify'),
  nodeAdapter: version('@nestjs/platform-node'),
  profile: 'release',
  nodeEnv: 'production',
  bunLock: hash('bun.lock'),
  cargoLock: hash('Cargo.lock'),
  binary: hash(`packages/native/nestjx.linux-${arch()}-${report.header.glibcVersionRuntime ? 'gnu' : 'musl'}.node`),
}
const ticks = Number(execFileSync('getconf', ['CLK_TCK']))
const page = Number(execFileSync('getconf', ['PAGESIZE']))
function usage(pid: number) {
  const stat = readFileSync(`/proc/${pid}/stat`, 'utf8')
  const fields = stat.slice(stat.lastIndexOf(')') + 2).split(' ')
  return {
    cpu: (Number(fields[11]) + Number(fields[12])) / ticks,
    rssBytes: Number(fields[21]) * page,
  }
}

const results: (Awaited<ReturnType<typeof measure>> & {
  target: string
  iteration: number
  rssBytes: number
  cpuPercent: number
})[] = []
for (let round = 0; round < settings.iterations; round++) {
  for (const target of [...targets.slice(round), ...targets.slice(0, round), 'rust-reference']) {
    const rust = target === 'rust-reference'
    const routes = rust ? scenarios.filter(({ path }) => path === '/json') : scenarios
    const child = rust
      ? spawn(reference, [], { stdio: ['pipe', 'pipe', 'inherit'] })
      : fork(new URL(`../${target}/main.mjs`, import.meta.url), [], {
          env: { ...process.env, NODE_ENV: 'production' },
        })
    const exited = once(child, 'exit')
    try {
      const signal = AbortSignal.timeout(10000)
      const [value] = child.stdout
        ? await once(child.stdout, 'data', { signal })
        : await once(child, 'message', { signal })
      const port = Number(value)
      assert(Number.isInteger(port) && port > 0 && child.pid)
      await verify(port, routes, rust)
      for (const concurrency of settings.concurrency) {
        for (const scenario of routes) {
          await measure(port, scenario, concurrency, settings.warmupSeconds)
          const before = usage(child.pid)
          const metrics = await measure(port, scenario, concurrency, settings.durationSeconds)
          const { cpu, rssBytes } = usage(child.pid)
          const cpuPercent = ((cpu - before.cpu) * 100000) / metrics.elapsedMs
          assert(Number.isFinite(cpuPercent) && rssBytes > 0)
          results.push({ target, iteration: round + 1, ...metrics, rssBytes, cpuPercent })
          console.log(
            round + 1,
            target,
            concurrency,
            scenario.path,
            Math.round(metrics.rps),
            metrics.errors,
            metrics.timeouts,
          )
        }
      }
    } finally {
      if (child.connected) child.disconnect()
      child.stdin?.end()
      const timer = setTimeout(() => child.kill(), 5000)
      const [code] = await exited
      clearTimeout(timer)
      assert.equal(code, 0, target)
    }
  }
}

const summary = []
for (const row of results.filter((r) => r.iteration === 1)) {
  const { target, path, concurrency } = row
  const runs = results.filter(
    (r) => r.target === target && r.path === path && r.concurrency === concurrency,
  )
  assert.equal(runs.length, settings.iterations)
  const rates = runs.map((r) => r.rps).sort((a, b) => a - b)
  summary.push({
    target,
    path,
    concurrency,
    min: rates[0],
    median: rates[Math.floor(rates.length / 2)],
    max: rates.at(-1),
  })
}
mkdirSync('benchmarks/results', { recursive: true })
const file = `benchmarks/results/${started.replaceAll(':', '-')}.json`
writeFileSync(file, `${JSON.stringify({ environment, settings, results, summary }, null, 2)}\n`, {
  flag: 'wx',
})
console.table(summary)
console.log(file)
