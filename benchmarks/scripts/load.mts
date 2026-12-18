import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'

const json = '{"message":"hello"}'
const auth = 'Bearer benchmark'
export type Scenario = {
  path: string
  status: number
  expected: string
  body?: string
  authorization?: string
}
export const scenarios: Scenario[] = [
  { path: '/text', status: 200, expected: 'hello' },
  { path: '/json', status: 200, expected: json },
  { path: '/items/42', status: 200, expected: '{"id":"42"}' },
  { path: '/echo', body: json, status: 201, expected: json },
  { path: '/validate', body: json, status: 201, expected: json },
  { path: '/guard', authorization: auth, status: 200, expected: '{"allowed":true}' },
  { path: '/exception', status: 400, expected: '{"error":"expected"}' },
]

export const timeoutMs = 2000
export const workers = 4

export async function measure(
  port: number,
  scenario: Scenario,
  concurrency: number,
  seconds: number,
) {
  const { path, body, authorization, status } = scenario
  const { stdout } = await promisify(execFile)(
    'oha',
    [
      '--no-tui',
      '--output-format',
      'json',
      '--worker-threads',
      String(workers),
      '-w',
      '-z',
      `${seconds}s`,
      '-c',
      String(concurrency),
      '-t',
      `${timeoutMs}ms`,
      ...(body ? ['-m', 'POST', '-T', 'application/json', '-d', body] : []),
      ...(authorization ? ['-H', `Authorization: ${authorization}`] : []),
      `http://127.0.0.1:${port}${path}`,
    ],
    { timeout: (seconds + 15) * 1000 },
  )
  const { summary, latencyPercentiles, statusCodeDistribution, errorDistribution } =
    JSON.parse(stdout)
  const sum = (counts: Record<string, number>) => Object.values(counts).reduce((a, b) => a + b, 0)
  const success = statusCodeDistribution[status] ?? 0
  const total = sum(statusCodeDistribution) + sum(errorDistribution)
  const timeouts = errorDistribution.timeout ?? 0
  const errors = total - success - timeouts
  assert(total > 0 && summary.total >= seconds * 0.99)
  const latency = (key: string) =>
    latencyPercentiles[key] == null ? null : latencyPercentiles[key] * 1000
  return {
    path,
    concurrency,
    elapsedMs: summary.total * 1000,
    success,
    errors,
    timeouts,
    errorRate: errors / total,
    timeoutRate: timeouts / total,
    rps: success / summary.total,
    p50Ms: latency('p50'),
    p95Ms: latency('p95'),
    p99Ms: latency('p99'),
    statusCodeDistribution,
    errorDistribution,
  }
}
