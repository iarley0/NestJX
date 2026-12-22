# Infrastructure efficiency benchmark

This suite compares the same NestJS controllers and DTOs on NestJX, Express,
Fastify, and the official NodeAdapter. It is intended to measure resource cost
under identical SLOs—not to infer savings from raw throughput.

## Requirements and execution

Linux with cgroup v2, Docker, Bun, Node.js, Python 3, and `oha` 1.17+ on the host. The
load generator is a host process, outside the app container and its resource
limits. Every application process and all its threads (V8, libuv, Tokio/Rust)
run inside the same Docker cgroup, constrained with CPU quota and memory limit.
The runner verifies `cpu.max` and `memory.max` inside the app cgroup for every
sample. The load generator is outside that cgroup.
PostgreSQL, when needed, runs in a separate unconstrained container; its cost
is not included in the application measurements.

Build and run all adapters, six profiles, representative workloads, and three
repetitions per rate (default `--warmup 5 --duration 30 --repetitions 3`). The
prices below are placeholders, not cloud pricing evidence.

```sh
bun run benchmark:cost-efficiency -- \
  --warmup 5 --duration 30 --repetitions 3 \
  --monthly-requests 1000000000 \
  --cpu-usd-per-vcpu-hour 0.04 \
  --memory-usd-per-gib-hour 0.005 \
  --egress-usd-per-gb 0.09
```

The resource profile indices are `0=0.5/128`, `1=0.5/256`, `2=1/256`,
`3=1/512`, `4=2/512`, and `5=2/1024` (vCPU/MiB). Narrow local checks with
`--adapters nestjx --profiles 2 --scenarios json --rates 4000 8000 12000`.
Supported scenarios include `edge-offload` (25,122-byte JSON catalog, gzip/br,
HS256 JWT, rate limit, and 20% public cache hits), `json` (trivial 19-byte
uncompressed `GET /json`), small and medium JSON, validation, JWT, PostgreSQL,
authenticated PostgreSQL, mixed (JWT guard, PostgreSQL query and JSON assembly),
and compression. PostgreSQL scenarios start a uniquely named disposable local
PostgreSQL container unless `--database-url` is set.

The runner ramps through strictly increasing constant-arrival rates (`oha -q`,
defaulting to the doubling ladder `100` through `102400`) and stops after the
first rate where any repetition fails the SLO (`p95 <= 50 ms`, `p99 <= 100 ms`,
zero unexpected errors, zero timeouts, and no observed OOM). It reports the highest tested
rate where all repetitions pass. This is a stepped ceiling rather than a binary
search: supply a finer `--rates` ladder around the capacity of interest when
higher resolution is needed. A sample is rejected if the load generator misses
its offered arrival rate or if required cgroup/event-loop metrics are
unavailable; the output flags when all tested rates pass
(`capacitySearchCensored: true`). `--loadgen-max-concurrency` defaults to `512`
(split 20%/80% across both streams in `edge-offload`) so total client keep-alive
sockets stay below NestJX's default `maxConnections: 1024` while remaining well
above `maxConcurrentRequests: 128`. SLOs, rates, duration, repetitions, timeout
and compression levels are configurable in `run.py`. All adapters use the same
one-byte compression threshold, matching gzip levels and Brotli quality; Brotli
uses generic mode (the native encoder's default). NestJX uses its default
128-request admission limit rather than a benchmark-only raised concurrency
setting.

For `edge-offload`, two concurrent `oha` processes split the offered arrival
rate 80% to authenticated `GET /catalog` and 20% to public `GET /public` (rates
must be divisible by five). Preflight checks that an invalid bearer token gets
HTTP 401, verifies that identity responses are between 16 KiB and 32 KiB
(25,122 B), confirms decompressed JSON equality and matching `Content-Encoding`
on both routes, checks `x-ratelimit-remaining >= 0`, and verifies
`x-nestjx-cache: HIT` on NestJX. During the measured window, the runner verifies
that reported cache hits cover every successful `/public` response (20% of total
traffic). NestJX enforces rate limiting, HS256 JWT verification, and response
caching in Rust (`@Edge` / `RustAdapter` `edge`), while Express, Fastify, and
NodeAdapter execute equivalent NestJS guards and an in-process JSON response
cache with the same TTL (300 s) and token-bucket rate limit (`100,000` capacity
and refill/s). Combined `edge-offload` latency percentiles take the conservative
maximum across the public and private streams, while `rawLoad` retains both full
`oha` reports.

Compression preflights identity, gzip and Brotli responses, checks actual
`Content-Encoding`, decompresses and parses the response, and records compressed
and identity sizes. It exercises each configured level. The baseline uses the
same NestJS endpoints with adapter-native middleware and NestJX native
compression; it does not include a reverse-proxy baseline. A proxy is not
included because no deployment proxy or config was specified; add a separately
constrained proxy tier before treating proxy compression as an application
comparison.

Raw result files are written to `benchmarks/results/` and contain source commit,
server binary/code hashes, runtime and hardware information, per-repetition
latencies, successful/offered throughput, CPU time, cgroup throttling and
memory, RSS/PSS where readable, OOM events, event-loop delay, and HTTP response
body bytes per response (not headers or transport overhead). An unsuccessful
app startup or OOM is retained as a failed sample.
`memory.current` immediately before load is the warmed idle measurement;
`memory.peak` is cgroup peak usage. User/system CPU time and throttling are
cgroup counter deltas over the timed interval, so all app threads are included.
RSS/PSS are sampled from the app process. System-wide host contention can still
affect results and should be recorded when publishing comparisons.
The event-loop histogram is reset after warm-up and read directly after the
timed load.

## Verified single-profile results (1 vCPU / 256 MiB)

Both reproducible runs below were recorded with clean git state
(`workingTreeDirty: false`) on Linux x64 (AMD Ryzen 7 5700G, 16 logical CPUs),
Docker `node:24-bookworm-slim` (`v24.24.0`), NestJS 12.7.2, Rust 1.100.1, and
`oha 1.17.0` using 5 s warm-up, 30 s measured windows, and 3 repetitions per
rate on profile 2 (`1 vCPU / 256 MiB`).

### Edge-offload (`gzip` and `br`, level 5)

```sh
bun run benchmark:cost-efficiency -- \
  --profiles 2 --scenarios edge-offload --compression-levels 5 \
  --rates 400 800 1200 1600 2000 2400 2800
```

Raw output: [cost-efficiency-20261221T221132226131Z.json](../benchmarks/results/cost-efficiency-20261221T221132226131Z.json)
(commit `0977772`). Identity payload: 25,122 B; gzip level 5: 2,652 B (`nestjx`)
and 2,699 B (Express, Fastify, Node); Brotli level 5: 1,704 B across all four
adapters. Cache hit fraction was `0.200` on every passing repetition. All eight
`(adapter, encoding)` cells saturated uncensored (`capacitySearchCensored: false`).

| Adapter | Encoding | Max SLO RPS | Next step | p50 / p95 / p99 (ms) | Event-loop p99 (ms) | Peak mem (MiB) | RSS (MiB) | CPU (s/1M) |
| --- | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| `nestjs-express` | gzip | 800 | 0/3 at 1,200 | 0.47 / 0.96 / 1.63 | 20.99 | 82.8 | 131.3 | 871.8 |
| `nestjs-node` | gzip | 800 | 2/3 at 1,200 | 0.42 / 0.85 / 1.51 | 20.97 | 76.8 | 127.1 | 825.5 |
| `nestjs-fastify` | gzip | 1,600 | 0/3 at 2,000 | 0.39 / 9.83 / 36.41 | 38.24 | 104.8 | 152.2 | 495.1 |
| `nestjx` | gzip | 1,600 | 2/3 at 2,000 | 0.45 / 0.84 / 2.69 | 20.96 | 70.4 | 122.2 | 561.3 |
| `nestjs-express` | br | 400 | 0/3 at 800 | 0.64 / 1.01 / 1.39 | 20.96 | 85.0 | 136.0 | 1,085.0 |
| `nestjs-node` | br | 400 | 1/3 at 800 | 0.61 / 0.95 / 1.38 | 20.94 | 83.3 | 134.5 | 1,034.0 |
| `nestjs-fastify` | br | 1,200 | 0/3 at 1,600 | 0.43 / 1.13 / 12.93 | 26.59 | 91.9 | 143.0 | 624.4 |
| `nestjx` | br | 1,200 | 0/3 at 1,600 | 0.51 / 0.89 / 1.27 | 20.87 | 71.9 | 124.6 | 692.4 |

At common passing rates where all four adapters passed 3/3 repetitions:

- `gzip` at 800 RPS (medians): `nestjx` p95 0.64 ms / p99 0.81 ms / 595.2 CPU s/1M / 70.2 MiB peak; `nestjs-fastify` p95 0.73 ms / p99 1.08 ms / 609.3 CPU s/1M / 82.4 MiB peak; `nestjs-node` p95 0.85 ms / p99 1.51 ms / 825.5 CPU s/1M / 76.8 MiB peak; `nestjs-express` p95 0.96 ms / p99 1.63 ms / 871.8 CPU s/1M / 82.8 MiB peak.
- `br` at 400 RPS (medians): `nestjx` p95 0.72 ms / p99 0.94 ms / 764.7 CPU s/1M / 70.6 MiB peak; `nestjs-fastify` p95 0.86 ms / p99 1.35 ms / 878.8 CPU s/1M / 80.1 MiB peak; `nestjs-node` p95 0.95 ms / p99 1.38 ms / 1,034.0 CPU s/1M / 83.3 MiB peak; `nestjs-express` p95 1.01 ms / p99 1.39 ms / 1,085.0 CPU s/1M / 85.0 MiB peak.

### Trivial `GET /json` caveat

```sh
bun run benchmark:cost-efficiency -- \
  --profiles 2 --scenarios json \
  --rates 4000 8000 12000 16000 20000 24000
```

Raw output: [cost-efficiency-20261221T233652544110Z.json](../benchmarks/results/cost-efficiency-20261221T233652544110Z.json)
(commit `e991d26`, `max_error_rate: 0.0`). All values are 3-repetition medians;
every `passedSlo: true` sample (48/48) recorded zero errors and zero timeouts.
All four adapters saturated uncensored (`capacitySearchCensored: false`).

| Adapter | Max SLO RPS | Next step | At max: p50 / p95 / p99 (ms) | At max: peak mem (MiB) | At 8,000 RPS: p95 / p99 (ms) | At 8,000 RPS: CPU (s/1M) |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| `nestjs-express` | 12,000 | 0/3 at 16,000 | 0.78 / 6.36 / 26.10 | 81.2 | 0.86 / 1.18 | 76.6 |
| `nestjs-fastify` | 20,000 | 0/3 at 24,000 | 0.81 / 8.74 / 41.61 | 90.3 | 0.51 / 0.72 | 47.8 |
| `nestjs-node` | 20,000 | 1/3 at 24,000 | 0.61 / 1.52 / 4.79 | 84.1 | 0.45 / 0.62 | 43.6 |
| `nestjx` | 8,000 | 2/3 at 12,000 | 0.17 / 0.35 / 0.54 | 69.2 | 0.35 / 0.54 | 53.3 |

On this 19-byte uncompressed route with no edge offload, `nestjs-node`,
`nestjs-fastify`, and `nestjs-express` reach higher single-vCPU zero-error SLO
ceilings than `nestjx`. At 12,000 RPS, `nestjx` passed 2/3 repetitions with 0
errors and 0 timeouts, while repetition 2 returned 66 HTTP 503 responses
(359,913 HTTP 200) from its default 128-permit admission limit.

The six-profile, multi-workload capacity matrix has not been run; these
single-profile runs do not establish broad cloud infrastructure savings.

The command writes raw measurements and, when `--monthly-requests` is supplied,
a companion `*-cost.json` ranking the lowest modeled monthly total per workload
among tested profiles that pass the SLO and can serve the specified average
monthly rate. That makes the benchmark and ranking one reproducible invocation.
Resource-based pricing bills the selected profile's configured vCPU and memory
limits, not observed RSS; fixed-instance pricing uses the supplied hourly rate.
When cost modeling is enabled, supply both resource rates or a fixed-instance
rate, plus an explicit egress price (use `0` only if zero egress cost is an
intentional assumption). Omitted prices never imply free infrastructure.

## Cost model

The model does not fetch or assume cloud prices. The values below are
illustrative only; replace them with validated prices for the target provider
and region. It can also be run directly:

```sh
python3 benchmarks/cost-efficiency/cost-model.py benchmarks/results/cost-efficiency-<timestamp>.json \
  --monthly-requests 1000000000 \
  --cpu-usd-per-vcpu-hour 0.04 \
  --memory-usd-per-gib-hour 0.005 \
  --egress-usd-per-gb 0.09
```

Add `--fixed-instance-usd-per-hour` (and optional `--instance-vcpu` and
`--instance-memory-mib`) for a fixed-instance estimate. Results include CPU
and memory cost per million requests, egress cost, capacity-based replica count,
minimum tested profile, and monthly fixed-instance cost where applicable.
Response-body egress is derived from the measured response size by default;
`--egress-gb-per-million` overrides it when accounting for additional wire
overhead or a separately measured network profile.
Monthly replica planning spreads the supplied monthly volume evenly across a
30-day month; it does not account for peaks, redundancy, database, proxy,
storage, support, discounts, taxes, or idle headroom. Validate pricing,
availability targets, and demand shape before using the estimate. Neither this
model nor the historical compression diagnostic establishes actual cloud
savings.

## Historical gzip anomaly

The previous compression diagnostic reports NestJX median gzip throughput of
12,703 RPS versus 12,535 RPS for identity (a 1.34% difference). The three paired
NestJX samples were identity 12,531/12,535/13,162 RPS and gzip
12,202/13,144/12,703 RPS: gzip was faster in only one of three rounds. Their
run-to-run coefficients of variation were 2.33% and 3.03%, respectively. This
small median reversal is not proof that compression is faster. The diagnostic
used a closed-loop load and adapter-specific compression plugins; it did not
record CPU cost, byte counts, latency distributions, or equivalent compression
settings. Compression can change socket I/O and the measured bottleneck, while
host scheduling and run-to-run spread can reverse small differences.
The new open-loop, cgroup-constrained test checks wire encoding and payload
integrity and records resources. The historical result is preserved in
`.audit/cost-baseline.json`; no production optimization was made based on it.
