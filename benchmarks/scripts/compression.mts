import assert from 'node:assert/strict'
import { execFileSync, fork } from 'node:child_process'
import { once } from 'node:events'
import { mkdirSync, writeFileSync } from 'node:fs'

const targets = ['nestjs-express', 'nestjs-fastify', 'nestjs-node', 'nestjx'] as const
const encodings = ['gzip', 'br'] as const
const concurrency = 64
const warmupSeconds = 3
const durationSeconds = 5
const rounds = 3
const payload = { payload: 'x'.repeat(32754) }
const largeJson = JSON.stringify(payload)
assert.equal(Buffer.byteLength(largeJson), 32 * 1024)

type Sample = {
  target: (typeof targets)[number]
  kind: 'compressed' | 'uncompressed' | 'uncompressed-default'
  encoding?: (typeof encodings)[number]
  round: number
  rps: number
  responses: number
  errors: number
  timeouts: number
}

function runOha(port: number, path: string, acceptEncoding: string, duration: number) {
  const output = execFileSync(
    'oha',
    [
      '--no-tui',
      '--output-format',
      'json',
      '--worker-threads',
      '4',
      '-w',
      '-z',
      `${duration}s`,
      '-c',
      String(concurrency),
      '-t',
      '2000ms',
      '-H',
      `Accept-Encoding: ${acceptEncoding}`,
      `http://127.0.0.1:${port}${path}`,
    ],
    { encoding: 'utf8', timeout: (duration + 15) * 1000 },
  )
  const result = JSON.parse(output) as {
    summary: { total: number }
    statusCodeDistribution: Record<string, number>
    errorDistribution: Record<string, number>
  }
  const responses = result.statusCodeDistribution['200'] ?? 0
  const timeouts = result.errorDistribution.timeout ?? 0
  const errors = Object.values(result.statusCodeDistribution).reduce((sum, n) => sum + n, 0) -
    responses + Object.values(result.errorDistribution).reduce((sum, n) => sum + n, 0)
  assert(responses > 0)
  return {
    rps: responses / result.summary.total,
    responses,
    errors,
    timeouts,
  }
}

async function check(port: number, encoding?: string) {
  const path = '/json-32k'
  const response = await fetch(`http://127.0.0.1:${port}${path}`, {
    headers: {
      'accept-encoding': encoding ?? 'identity',
      connection: 'close',
    },
  })
  assert.equal(response.status, 200)
  if (encoding) assert.equal(response.headers.get('content-encoding'), encoding)
  else assert.equal(response.headers.get('content-encoding'), null)
  const received = await response.json()
  assert.deepEqual(received, payload)
}

const samples: Sample[] = []
const started = new Date().toISOString()
for (let round = 0; round < rounds; round++) {
  const ordered = [...targets.slice(round), ...targets.slice(0, round)]
  for (const target of ordered) {
    const child = fork(new URL(`../${target}/main.mjs`, import.meta.url), [], {
      env: {
        ...process.env,
        NODE_ENV: 'production',
        NESTJX_BENCH_COMPRESS: '1',
      },
    })
    const exited = once(child, 'exit')
    try {
      const [rawPort] = await once(child, 'message')
      const port = Number(rawPort)
      assert(Number.isInteger(port) && port > 0)

      await check(port)
      runOha(port, '/json-32k', 'identity', 2)
      const uncompressed = runOha(port, '/json-32k', 'identity', durationSeconds)
      samples.push({
        target,
        kind: 'uncompressed',
        round: round + 1,
        ...uncompressed,
      })

      for (const encoding of encodings) {
        await check(port, encoding)
        runOha(port, '/json-32k', encoding, warmupSeconds)
        const measured = runOha(port, '/json-32k', encoding, durationSeconds)
        samples.push({
          target,
          kind: 'compressed',
          encoding,
          round: round + 1,
          ...measured,
        })
      }
    } finally {
      if (child.connected) child.disconnect()
      const timer = setTimeout(() => child.kill(), 5000)
      const [code] = await exited
      clearTimeout(timer)
      assert.equal(code, 0, target)
    }
  }
}

for (let round = 0; round < rounds; round++) {
  const env: NodeJS.ProcessEnv = { ...process.env, NODE_ENV: 'production' }
  delete env.NESTJX_BENCH_COMPRESS
  const child = fork(new URL('../nestjx/main.mjs', import.meta.url), [], { env })
  const exited = once(child, 'exit')
  try {
    const [rawPort] = await once(child, 'message')
    const port = Number(rawPort)
    assert(Number.isInteger(port) && port > 0)
    await check(port)
    runOha(port, '/json-32k', 'identity', 2)
    samples.push({
      target: 'nestjx',
      kind: 'uncompressed-default',
      round: round + 1,
      ...runOha(port, '/json-32k', 'identity', durationSeconds),
    })
  } finally {
    if (child.connected) child.disconnect()
    const timer = setTimeout(() => child.kill(), 5000)
    const [code] = await exited
    clearTimeout(timer)
    assert.equal(code, 0, 'nestjx default compression')
  }
}

const summary = []
for (const target of targets) {
  for (const kind of ['uncompressed', 'compressed'] as const) {
    for (const encoding of kind === 'compressed' ? encodings : [undefined]) {
      const matching = samples.filter(
        (sample) => sample.target === target && sample.kind === kind && sample.encoding === encoding,
      )
      const rates = matching.map((sample) => sample.rps).sort((a, b) => a - b)
      assert.equal(rates.length, rounds)
      summary.push({
        target,
        kind,
        ...(encoding && { encoding }),
        concurrency,
        minRps: rates[0],
        medianRps: rates[Math.floor(rates.length / 2)],
        maxRps: rates.at(-1),
        medianResponses: [...matching].sort((a, b) => a.responses - b.responses)[1]?.responses,
      })
    }
  }
}
const defaultOff = samples
  .filter((sample) => sample.kind === 'uncompressed-default')
  .sort((a, b) => a.rps - b.rps)
assert.equal(defaultOff.length, rounds)
summary.push({
  target: 'nestjx',
  kind: 'uncompressed-default',
  concurrency,
  minRps: defaultOff[0]?.rps,
  medianRps: defaultOff[Math.floor(rounds / 2)]?.rps,
  maxRps: defaultOff.at(-1)?.rps,
})

mkdirSync('benchmarks/results', { recursive: true })
const file = `benchmarks/results/compression-${started.replaceAll(':', '-')}.json`
writeFileSync(
  file,
  `${JSON.stringify({
    started,
    oha: execFileSync('oha', ['--version'], { encoding: 'utf8' }).trim(),
    node: process.version,
    bun: execFileSync('bun', ['--version'], { encoding: 'utf8' }).trim(),
    rust: execFileSync('rustc', ['--version'], { encoding: 'utf8' }).trim(),
    payloadBytes: Buffer.byteLength(largeJson),
    concurrency,
    warmupSeconds,
    durationSeconds,
    rounds,
    samples,
    summary,
  }, null, 2)}\n`,
  { flag: 'wx' },
)
console.table(summary)
console.log(file)
