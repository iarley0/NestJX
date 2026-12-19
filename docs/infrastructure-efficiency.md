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

Build and run all adapters, six profiles, representative workloads, and five
repetitions per rate. The prices below are placeholders, not cloud pricing
evidence.

```sh
bun run benchmark:cost-efficiency -- \
  --duration 10 --warmup 2 --repetitions 5 \
  --monthly-requests 1000000000 \
  --cpu-usd-per-vcpu-hour 0.04 \
  --memory-usd-per-gib-hour 0.005 \
  --egress-usd-per-gb 0.09
```

The resource profile indices are `0=0.5/128`, `1=0.5/256`, `2=1/256`,
`3=1/512`, `4=2/512`, and `5=2/1024` (vCPU/MiB). Narrow local checks with
`--adapters nestjx --profiles 0 --scenarios small --rates 50 100`. Supported
scenarios include small and medium JSON, validation, JWT, PostgreSQL,
authenticated PostgreSQL, mixed (JWT guard, PostgreSQL query and JSON assembly),
and compression. PostgreSQL scenarios start a uniquely named disposable local
PostgreSQL container unless `--database-url` is set.

The runner tests each supplied constant-arrival rate (`oha -q`), then reports
the highest tested rate meeting p95 <= 50 ms, p99 <= 100 ms, unexpected errors
<= 0.1%, and no observed OOM. This is a tested ceiling, not a binary-searched
capacity estimate: provide a sufficiently fine `--rates` ladder around the
capacity of interest. A sample is rejected if the load generator misses its
offered arrival rate or if required cgroup/event-loop metrics are unavailable;
the output flags when the highest passing tested rate makes the search
right-censored. SLOs, rates, duration, repetitions, timeout and compression
levels are configurable in `run.py`. All adapters use the same one-byte
compression threshold, matching gzip levels and Brotli quality; Brotli uses
generic mode (the native encoder's default).
NestJX uses its default 128-request admission limit rather than a benchmark-only
raised concurrency setting.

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

Current evidence is intentionally scoped: a single-profile smoke exercises
every workload and compression encoding/level, and a five-repetition rate
ladder compares the small-JSON route at one profile. The six-profile,
multi-workload capacity matrix has not been run; neither smoke data nor the
representative ladder supports broad infrastructure-savings claims.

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
