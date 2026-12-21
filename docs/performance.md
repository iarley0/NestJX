# Phase 7 performance

## Native compression benchmark status

The opt-in native response compression path is covered by real HTTP tests for gzip, Brotli and Zstandard, including decompressed JSON integrity. A preliminary 32 KiB JSON benchmark against Express, Fastify, NodeAdapter and NestJX is available ([raw results](../benchmarks/results/compression-2026-12-18T23-35-50.901Z.json)): it ran gzip and Brotli, but not Zstandard, with 64 connections, three 5-second rounds and 39 samples. It recorded no errors or timeouts, but lacks host, OS, CPU and build-hash metadata, so it is insufficient for reproducible comparative performance claims. The existing Phase 7 tables below are uncompressed and must not be used as compression performance evidence. Do not infer a throughput gain from compression correctness tests.

## What changed

With 64 connections, switching between the original and optimized builds on the same host gave **+13.7% GET JSON, +12.4% POST JSON and +16.2% exception throughput**. With 256 connections and 256 configured request permits, bounded backpressure eliminated 8,494,890 HTTP 503s seen across the baseline matrix. Default deployments still admit at most 128 concurrent requests.

The [baseline](../benchmarks/results/baseline-phase7.json) and [optimized run](../benchmarks/results/optimized-phase7.json) each contain 348 measurements and 116 three-run summaries with minimum, median and maximum throughput. The generator, runner, machine, versions, lockfiles, Rust reference and settings match. See [reproduction and metric definitions](benchmarks.md). This was Linux x64 on a Ryzen 7 5700G with Node 24.22.2, NestJS 12.7.2, Rust 1.100.1 and Bun 1.4.5.

## Fairness and calibration

All four entry points already shared the same Nest controller, `ValidationPipe({ transform: true, whitelist: true })`, disabled Nest logger, guards, exception and response bodies. All use their adapter's JSON parser. Express and Node defaulted to 100 KiB, Fastify and NestJX to 1 MiB. We set the latter two to 100 KiB in the benchmark and disabled Fastify logging explicitly. The timed payload is the same 19-byte JSON object. Preflight confirmed parsed echo semantics, invalid and oversized input handling, DTO rejection, guard denial, media types, status and body on all four. Parser implementations and incidental response headers still differ.

The benchmark sets NestJX's request limit to 256 in both builds so the configured admission ceiling covers the matrix. The separate Node-API queue stays at 128. The reference serves a static JSON body over the same Rust HTTP stack with no Node or framework code.

No oha, wrk, k6 or autocannon was installed. We built oha 1.17.0 locally with Cargo. Across both passes plain Rust sustained 251k–322k median RPS. This demonstrates headroom above the Nest results for this payload. Shared CPU, loopback and closed-loop traffic still limit conclusions about maximum server capacity. The original one-second results used a different generator.

## Full matrices

Tables show before → after median expected-status responses per second. Percentage changes compare medians. Even the unchanged reference improved 10–13%, so the full deltas include host drift. Use the alternating results below for attribution.

### GET /json

| Connections | Express | Fastify | Node | NestJX |
| --- | ---: | ---: | ---: | ---: |
| 16 | 16,893 → 17,474 (+3.4%) | 29,935 → 31,433 (+5.0%) | 33,038 → 33,524 (+1.5%) | 40,193 → 52,144 (+29.7%) |
| 64 | 16,973 → 17,210 (+1.4%) | 28,046 → 30,848 (+10.0%) | 31,251 → 33,345 (+6.7%) | 39,141 → 51,024 (+30.4%) |
| 128 | 16,353 → 17,037 (+4.2%) | 27,107 → 30,396 (+12.1%) | 30,433 → 33,070 (+8.7%) | 39,013 → 50,309 (+29.0%) |
| 256 | 16,162 → 16,815 (+4.0%) | 27,366 → 29,742 (+8.7%) | 29,039 → 31,758 (+9.4%) | 28,663 → 50,704 (+76.9%) |

### Plain Rust calibration only

| Connections | GET /json |
| --- | ---: |
| 16 | 251,036 → 281,601 (+12.2%) |
| 64 | 279,658 → 316,016 (+13.0%) |
| 128 | 288,755 → 321,977 (+11.5%) |
| 256 | 288,892 → 319,056 (+10.4%) |

### NestJX by route

| Route | 16 | 64 | 128 | 256 |
| --- | ---: | ---: | ---: | ---: |
| /text | 42,822 → 57,086 (+33.3%) | 43,455 → 57,225 (+31.7%) | 42,775 → 57,282 (+33.9%) | 31,920 → 56,463 (+76.9%) |
| /json | 40,193 → 52,144 (+29.7%) | 39,141 → 51,024 (+30.4%) | 39,013 → 50,309 (+29.0%) | 28,663 → 50,704 (+76.9%) |
| /items/42 | 36,506 → 45,914 (+25.8%) | 36,427 → 46,482 (+27.6%) | 36,730 → 45,617 (+24.2%) | 25,898 → 44,896 (+73.4%) |
| /echo | 32,979 → 41,325 (+25.3%) | 32,798 → 41,655 (+27.0%) | 32,915 → 40,939 (+24.4%) | 22,905 → 40,336 (+76.1%) |
| /validate | 22,310 → 26,662 (+19.5%) | 22,061 → 26,224 (+18.9%) | 22,291 → 25,929 (+16.3%) | 15,503 → 25,993 (+67.7%) |
| /guard | 36,951 → 47,335 (+28.1%) | 37,021 → 46,704 (+26.2%) | 36,000 → 46,177 (+28.3%) | 26,412 → 45,710 (+73.1%) |
| /exception | 28,102 → 35,135 (+25.0%) | 27,751 → 35,236 (+27.0%) | 26,590 → 34,625 (+30.2%) | 19,951 → 34,501 (+72.9%) |

The baseline had 114,590,816 expected statuses and one Express timeout on /validate at 256. All 8,494,890 unexpected statuses were NestJX 503s at 256 (61.74% of attempts at that level). The optimized matrix had 130,702,321 expected statuses and zero unexpected statuses. Five requests timed out on /validate at 256, four Express and one Node. Neither build timed out on NestJX.

### NestJX GET /json resource cost

Each figure is the median of three samples. Latencies are in ms, RSS in MiB, and 100% CPU equals one logical core. At 256, fast 503 responses are part of the baseline latency distribution. The p50 and p95 increases there coincide with serving all requests. At lower levels, CPU consumption rose while throughput increased.

| Connections | p50 | p95 | p99 | CPU % | RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| 16 | 0.31 → 0.26 | 0.58 → 0.40 | 0.74 → 0.58 | 235.75 → 256.69 | 321.0 → 320.6 |
| 64 | 1.30 → 1.05 | 2.42 → 1.91 | 8.78 → 8.02 | 236.43 → 255.75 | 353.2 → 355.6 |
| 128 | 2.65 → 2.14 | 5.10 → 4.28 | 10.90 → 9.55 | 240.29 → 255.60 | 360.2 → 364.7 |
| 256 | 3.25 → 4.25 | 7.61 → 11.21 | 14.23 → 12.57 | 429.03 → 258.54 | 372.9 → 377.4 |

## Profiling

After building the release suite, run `node benchmarks/dist/scripts/profile.mjs`. It starts a fresh server under `node --cpu-prof` for each route. Profiles go to `benchmarks/dist/profiles/`. At 64 connections, each route had 3 s warm-up and 10 s measured load. Self-sample shares below use the last 10 seconds of each profile, including idle and GC. Each window contained about 9,400 samples.

| Route | Baseline native JS wrapper | Baseline request constructor | Response send, before → after |
| --- | ---: | ---: | ---: |
| /json | 17.1% | 2.8% | 8.0% → 3.5% |
| /echo | 15.9% | 3.3% | 7.6% → 2.6% |
| /items/42 | 18.6% | 2.5% | 7.9% → 3.3% |
| /exception | 16.3% | 2.7% | 6.7% → 3.2% |

- GET JSON line ticks in the entire baseline profile concentrated at `reply.finish` (1,549), header flattening (617) and JSON-to-Buffer conversion (259). Header lookup and assignment accounted for 293 ticks and query parsing for 48. The native JS wrapper includes the calls into the binding. V8's unattributed `(program)` frame took 36.8–45.6% of baseline samples and cannot be assigned to a specific native function.
- On POST, request parsing took 3.7% of baseline samples. On exceptions, Nest's `HttpException` constructor took 12.4%, the throwing controller 6.3% and `initMessage` 2.3%. Caching an exception or bypassing the filter would change the workload.
- Neither perf nor cargo-flamegraph was installed. A separate temporary release build timed every 256th request with Rust `Instant` and emitted stage timings keyed by request ID. Warm-up IDs were excluded. The probe was removed before throughput runs. The table shows median microseconds, with independent medians per stage.

| Route | Samples | Route and params | Body collection | Request fields | Body to Buffer | Enqueue to JS | JS entry to finish | Rust reply copy |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| /json | 1,706 | 0.24 | 0.12 | 0.84 | 0.03 | 1,197.65 | 17.38 | 0.05 |
| /echo | 1,363 | 0.24 | 0.35 | 0.97 | 0.06 | 1,530.57 | 20.74 | 0.10 |
| /items/42 | 1,460 | 0.45 | 0.13 | 0.86 | 0.04 | 1,407.01 | 19.01 | 0.08 |
| /exception | 1,152 | 0.23 | 0.12 | 0.80 | 0.03 | 2,001.12 | 28.09 | 0.11 |

Enqueue to JS spans `call_async_catch` submission to the cancellation getter. It includes queueing behind other JS work, scheduling, argument conversion and JS destructuring. It measures elapsed delay, not isolated ThreadsafeFunction CPU time. JS entry to finish includes handler execution, microtasks, response conversion and probe overhead. Request fields cover IDs, method, URI, route, parameters and headers. For these small bodies the measured copy cost did not justify changing ownership across runtimes.

## Changes retained

1. Above 128 configured requests, acquire a slot asynchronously before constructing the native JS payload. Release it when the thread-safe invocation returns. The HTTP deadline, request and JS permits, queue bound, cancellation and late-reply handling remain in force. The regression test delivered 129 of 160 responses before and 160 after.
2. Write header entries directly into one array, preserving repeated fields and order. Only allocate an empty Buffer when no payload exists. Header validation, JSON encoding and the Nest lifecycle are unchanged.

The [isolated trials](../benchmarks/results/trials-phase7.json) used three fresh NestJX processes per stage, with 3 s warm-up and 10 s measured per route at each level. Values are median RPS. Queue-only GET at 64 fell 0.2%, within run spread. We retained it for the large reduction in overload failures at 256. No other code changes were tried and reverted. Lazy request properties, new native response types, body ownership changes and exception shortcuts were left out.

| Connections | Route | Control | Queue only | Queue and response |
| ---: | --- | ---: | ---: | ---: |
| 64 | /json | 43,928 | 43,837 | 49,485 |
| 64 | /echo | 36,419 | 37,892 | 40,847 |
| 64 | /exception | 30,563 | 31,438 | 33,715 |
| 256 | /json | 32,291 | 44,293 | 48,412 |
| 256 | /echo | 25,698 | 37,000 | 39,716 |
| 256 | /exception | 22,013 | 31,041 | 32,834 |

To reduce host drift, [four extra paired rounds](../benchmarks/results/alternating-phase7.json) alternated build order at 64 connections. Both release binaries and compiled response modules matched the matrix hashes. All 24 samples had zero errors and timeouts. GET /json improved 44,811 → 50,950 (+13.7%), POST /echo 37,685 → 42,346 (+12.4%) and GET /exception 30,117 → 34,986 (+16.2%). These local medians carry no guarantee for a different workload.

## Sustained memory and cleanup

After building the release suite, run either command from the repository root.

```sh
NODE_ENV=production node --expose-gc tests/stress/soak.mjs
NODE_ENV=production node --expose-gc tests/stress/soak.mjs 10
```

The [soak](../tests/stress/soak.mjs) uses 32 connections and the shared Nest application. Each cycle runs GET JSON, POST JSON and the expected 400 response for 60 seconds each. Every route also gets ten client aborts after JS entry and ten intentional 504s from a 750 ms handler under a 500 ms deadline. A warm-up pair runs before the initial sample. Memory and native counters are sampled about every five seconds. Each idle checkpoint follows five seconds without load and three forced GC passes. The test checks for zero connections, active requests and JS permits, successful normal traffic and at most 1 MiB growth each in external and ArrayBuffer memory.

| Run | Measured responses | RSS MiB | heapUsed MiB | external MiB | arrayBuffers MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Baseline, 3 min](../benchmarks/results/soak-baseline-phase7.json) | 5,802,607 | 299.77 → 359.26 | 19.97 → 19.67 | 4.256 → 4.251 | 0.316 → 0.316 |
| [Optimized, 3 min](../benchmarks/results/soak-optimized-phase7.json) | 7,581,421 | 361.66 → 390.43 | 20.97 → 19.67 | 4.256 → 4.251 | 0.316 → 0.316 |
| [Optimized, 30 min](../benchmarks/results/soak-30min-phase7.json) | 75,107,761 | 352.80 → 387.07 | 20.97 → 20.22 | 4.256 → 4.251 | 0.316 → 0.316 |

Each row compares warmed and final post-GC samples in one process. The first soak overlapped setup and smoke checks, so its throughput is unsuitable for comparison. Final RSS differed by 31 MiB between the short runs, which started 62 MiB apart. A [three-cycle repeat](../benchmarks/results/soak-repeat-phase7.json) showed post-GC RSS of 350.45, 353.33 and 360.58 MiB, motivating the longer run.

In the ten-cycle run, post-GC RSS was 383.07 MiB after cycle one, 385.82 after cycle five and 387.07 after cycle ten. Heap used rose 0.54 MiB between the first and last cycles while the test retained its samples. All ten checkpoints had exactly 4,457,856 external bytes and 331,857 ArrayBuffer bytes, zero connections, zero active HTTP requests and zero callback permits held. All 301 intentional timeouts and 301 aborts occurred. No measured request failed.

We found no confirmed leak to fix. The data support stable buffer and callback counts within this window. RSS remained above the warm baseline and rose 4 MiB after cycle one. RSS alone cannot distinguish allocator retention from a slow native leak. Longer production-like runs with allocator profiling would help resolve that small trend.

## Readiness

The Linux x64 results support starting Phase 8 CI and packaging work. The remaining measured costs include JS queue delay, Node-API response conversion, GC and Nest exception construction. At 64 connections GET JSON used about 2.56 logical CPUs after optimization. Capacity planning should account for this cost. Other operating systems, architectures, packaged binary loading and npm distribution remain unverified.
