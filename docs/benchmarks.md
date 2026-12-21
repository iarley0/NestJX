# NestJS HTTP benchmarks

> For the current open-loop, cgroup-constrained 30-second SLO-ramp benchmarks—including the realistic `edge-offload` comparison (25 KiB JSON, gzip/br, JWT, rate limit, 20% cache hits) and the trivial `GET /json` caveat—see [infrastructure efficiency benchmarks](infrastructure-efficiency.md). This page documents the earlier closed-loop `oha` suite (`bun run benchmark`) and historical 2026-12-18 runs.

## Reproduce the run

The Phase 7 runner requires Linux with procfs, `getconf`, the [source build prerequisites](../README.md) and `oha` on PATH. We used the following commands from the repository root.

```sh
cargo install oha --version 1.17.0 --locked
bun install --frozen-lockfile
bun run benchmark
```

The command builds the release addon, adapter, TypeScript benchmark apps and plain Rust reference. It writes a timestamped JSON file in [benchmarks/results](../benchmarks/results). Allow about 77 minutes per matrix. A later `bun run build` restores the development addon.

## What is compared

All four entry points load [one NestJS module](../benchmarks/app.mts) in production with logging disabled. The Node column uses the official `@nestjs/platform-node`. See the [Phase 7 audit and results](performance.md) for limits, profiles and soak tests.

- Each of three rounds starts fresh server processes, one at a time, rotating the first Nest adapter. Each server handles seven routes in order at 16, 64, 128 and 256 connections. A separate [Rust reference](../crates/nestjx-http/examples/reference.rs) runs only GET /json at each level.
- Before timing, the [runner](../benchmarks/scripts/run.mts) checks status, media type and exact bodies. It also checks guard denial, DTO rejection, parsed JSON echo, malformed JSON and oversized JSON for all four Nest targets.
- Each sample uses separate 3 s warm-up and 10 s measured [oha processes](../benchmarks/scripts/load.mts), four native workers, HTTP/1.1 loopback keep-alive, a 2 s request timeout and draining of outstanding requests. Closed-loop clients reduce offered traffic when responses slow down.
- RPS counts only the expected status (including 400 for /exception) divided by oha elapsed seconds. Body equality is checked before timing. Latency percentiles cover **all HTTP responses**, including unexpected statuses. Unexpected status and transport errors count separately from timeouts. Both rates use all completed attempts as denominator.
- CPU is the change in server user and system ticks around the measured command divided by clock frequency and measured seconds, with 100% representing one logical CPU. End-of-sample resident pages include previous scenarios and concurrency levels. RSS is neither peak memory nor a per-request cost.
- JSON contains every sample and minimum, median and maximum RPS per cell. The Rust reference tests generator headroom for small responses on this host. It excludes Node-API, NestJS, DTOs and serialization.

## Historical local results, 2026-12-18

The following figures predate Phase 7. The original single-process Node client ran at 16 connections with 500 ms of warm-up and 1 s measurements. Its per-response checks and short windows make direct comparisons with the new runner unreliable.

[Raw results and environment](../benchmarks/results/2026-12-18T04-05-11.285Z.json) contain 84 measurements, with 1,446,915 successful responses, zero errors and zero timeouts. The Linux x64 host reported an AMD Ryzen 7 5700G, 16 available logical CPUs, Node 24.22.2, Bun 1.4.5, rustc 1.100.1 and NestJS 12.7.2. The runner records kernel, memory, adapter versions and SHA-256 hashes of both lockfiles and the release binary.

Each cell is the median of three runs. Throughput is rounded to the nearest successful request per second.

| Scenario | Express | Fastify | Node | NestJX |
| --- | ---: | ---: | ---: | ---: |
| GET /text | 15,555 | 18,031 | 18,594 | 19,034 |
| GET /json | 16,325 | 18,402 | 18,682 | 18,931 |
| GET /items/42 | 16,135 | 18,697 | 18,870 | 18,673 |
| POST /echo | 11,974 | 18,036 | 18,178 | 17,197 |
| POST /validate | 9,798 | 14,884 | 15,772 | 17,066 |
| GET /guard | 15,693 | 18,288 | 18,848 | 18,995 |
| GET /exception | 13,451 | 19,917 | 19,992 | 19,526 |

NestJX latency in milliseconds and server RSS in MiB follow. The raw file includes all four adapters' individual samples.

| Path | p50 | p95 | p99 | RSS |
| --- | ---: | ---: | ---: | ---: |
| /text | 0.737 | 1.452 | 1.751 | 216.0 |
| /json | 0.745 | 1.469 | 1.720 | 245.4 |
| /items/42 | 0.734 | 1.455 | 1.801 | 274.8 |
| /echo | 0.777 | 1.538 | 1.958 | 279.0 |
| /validate | 0.769 | 1.522 | 2.170 | 309.8 |
| /guard | 0.739 | 1.458 | 1.627 | 310.1 |
| /exception | 0.691 | 1.388 | 1.616 | 310.3 |

NestJX had lower median throughput than Fastify and Node on the dynamic path, JSON echo and exception scenarios. Its DTO validation throughput was higher on this run. Small differences can reflect noise. The client and server shared one machine and the client can limit throughput. Closed-loop load reduces offered traffic when responses slow down. These short runs exclude TLS, database access and sustained saturation. Repeat on dedicated hardware with longer runs and an independent load generator before making capacity decisions.
