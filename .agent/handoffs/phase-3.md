# NestJX Dual-Mode Phase 3

STATUS: DONE

## Scope and baseline

- Branch `perf/benchmarks-v2-readme` starts from `dc8e8cc8ed58e429f9c3094ab31d0280e279cc6c`
  (merged PR #14 on `main`).
- `.agent/handoffs/phase-2.md` was already present and complete (`STATUS: DONE`); no
  reconstruction was needed and no Phase 2 evidence gap was found.
- An earlier smoke file from an interrupted worker run was removed before recording
  reproducible benchmarks and committing.

## Files changed

- `benchmarks/cost-efficiency/run.py`: sets defaults `--warmup 5`, `--duration 30`,
  `--repetitions 3`, `--loadgen-max-concurrency 512`, and doubling `--rates` (`100` to
  `102400`); stops rate ramps after the first rate with any failed repetition; adds
  `edge-offload` (20% `/public` cache + 80% `/catalog` JWT, concurrency budget split
  20%/80%, preflight 401/16–32 KiB/compression/`x-ratelimit-remaining`/`x-nestjx-cache: HIT`,
  and measured cache-hit completeness) and `json` scenarios.
- `benchmarks/cost-efficiency/server.mts`: adds `EdgeWorkloads` (`/catalog` and `/public`
  25,122-byte JSON catalog, token-bucket rate limit `100,000` capacity/refill, HS256 JWT,
  300 s cache TTL) registered only when `BENCH_EDGE=1`, plus `GET /json`.
- `benchmarks/cost-efficiency/cost-model.py`: preserves `gzip`/`br` compression keys on
  `edge-offload` summary rows instead of collapsing them to `null`.
- `benchmarks/cost-efficiency/test_run.py`: 4 unit tests covering ramp saturation stop,
  right-censoring, `edge_load` 20/80 rate and concurrency split, and `cost-model.py`.
- `benchmarks/results/cost-efficiency-20261221T221132226131Z.json`: reproducible 30 s,
  3-rep `edge-offload` run (`workingTreeDirty: false`, commit `0977772`).
- `benchmarks/results/cost-efficiency-20261221T233652544110Z.json`: reproducible 30 s,
  3-rep `json` run (`workingTreeDirty: false`, commit `e991d26`, `max_error_rate: 0.0`,
  48/48 passing samples have 0 errors and 0 timeouts).
- `README.md`, `docs/infrastructure-efficiency.md`, `docs/benchmarks.md`: updated strictly
  to measured numbers from the two JSON files, including the trivial `/json` caveat.
- `.agent/handoffs/phase-3.md`: this handoff.

## Contracts and methodology

- Open-loop constant-arrival load (`oha 1.17.0` with `--latency-correction`) on the host
  against Docker `node:24-bookworm-slim` (`v24.24.0`) cgroup v2 containers (profile 2:
  `1 vCPU / 256 MiB`, verified via `cpu.max` and `memory.max`).
- SLO per repetition: `p95 <= 50 ms`, `p99 <= 100 ms`, zero unexpected errors,
  zero timeouts, zero OOM kills, offered rate attained (`>= 99%`), and complete
  cgroup/event-loop/cache telemetry. NestJX keeps its default `maxConcurrentRequests: 128`
  and `maxConnections: 1024`.
- Total client connections default to `<= 512` (split 102/410 in `edge-offload`) so `oha`
  never pre-opens >1,024 idle keep-alive sockets against NestJX's default `maxConnections`.
- `edge-offload` combines `public` and `private` latency percentiles conservatively via
  `max(public, private)` while storing both raw `oha` outputs under `rawLoad`.

## Benchmark results (1 vCPU / 256 MiB, warmup 5s, duration 30s, reps 3)

### Edge-offload (`cost-efficiency-20261221T221132226131Z.json`, uncensored)

Command:
`bun run benchmark:cost-efficiency -- --profiles 2 --scenarios edge-offload --compression-levels 5 --rates 400 800 1200 1600 2000 2400 2800`

- `nestjs-express`: gzip max 800 RPS (0/3 at 1,200; p95/p99 0.96/1.63 ms, peak 82.8 MiB,
  871.8 CPU s/1M); br max 400 RPS (0/3 at 800; p95/p99 1.01/1.39 ms, peak 85.0 MiB,
  1,085.0 CPU s/1M).
- `nestjs-node`: gzip max 800 RPS (2/3 at 1,200; p95/p99 0.85/1.51 ms, peak 76.8 MiB,
  825.5 CPU s/1M); br max 400 RPS (1/3 at 800; p95/p99 0.95/1.38 ms, peak 83.3 MiB,
  1,034.0 CPU s/1M).
- `nestjs-fastify`: gzip max 1,600 RPS (0/3 at 2,000; p95/p99 9.83/36.41 ms, peak
  104.8 MiB, event-loop p99 38.24 ms, 495.1 CPU s/1M); br max 1,200 RPS (0/3 at 1,600;
  p95/p99 1.13/12.93 ms, peak 91.9 MiB, event-loop p99 26.59 ms, 624.4 CPU s/1M).
- `nestjx`: gzip max 1,600 RPS (2/3 at 2,000; p95/p99 0.84/2.69 ms, peak 70.4 MiB,
  event-loop p99 20.96 ms, 561.3 CPU s/1M); br max 1,200 RPS (0/3 at 1,600; p95/p99
  0.89/1.27 ms, peak 71.9 MiB, event-loop p99 20.87 ms, 692.4 CPU s/1M).
- Wire sizes: 25,122 B identity; 2,652 B (`nestjx`) / 2,699 B (others) gzip level 5;
  1,704 B Brotli level 5 across all four. Verified `cacheHitFraction: 0.200`.

### Trivial `GET /json` caveat (`cost-efficiency-20261221T233652544110Z.json`, uncensored)

Command:
`bun run benchmark:cost-efficiency -- --profiles 2 --scenarios json --rates 4000 8000 12000 16000 20000 24000`

- `nestjs-express`: max 12,000 RPS (0/3 at 16,000; p95/p99 6.36/26.10 ms, peak 81.2 MiB;
  at 8,000 RPS: 76.6 CPU s/1M).
- `nestjs-fastify`: max 20,000 RPS (0/3 at 24,000; p95/p99 8.74/41.61 ms, peak 90.3 MiB;
  at 8,000 RPS: 47.8 CPU s/1M).
- `nestjs-node`: max 20,000 RPS (1/3 at 24,000; p95/p99 1.52/4.79 ms, peak 84.1 MiB;
  at 8,000 RPS: 43.6 CPU s/1M).
- `nestjx`: max 8,000 RPS (2/3 at 12,000; p95/p99 0.35/0.54 ms, peak 69.2 MiB, 53.3 CPU
  s/1M). At 12,000 RPS, rep 2 shed 66/359,979 requests with HTTP 503 under default
  `maxConcurrentRequests: 128`.
- All 48 passing samples have 0 errors and 0 timeouts.

## Verification commands and results

1. `PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s benchmarks/cost-efficiency -p 'test_*.py' -v` -> 4/4 OK.
2. `python3 benchmarks/cost-efficiency/cost-model.py benchmarks/results/cost-efficiency-20261221T221132226131Z.json --monthly-requests 1000000000 --cpu-usd-per-vcpu-hour 0.04 --memory-usd-per-gib-hour 0.005 --egress-usd-per-gb 0.09` -> 8 rows, separate `br` and `gzip` groups.
3. Markdown relative-link and raw-JSON numeric parity script on `README.md`,
   `docs/infrastructure-efficiency.md`, `docs/benchmarks.md` -> passed. `git diff --check`
   -> passed. No external `markdownlint` binary is installed on this host.
4. `bun run ci:local` -> exit 0 (2m25s) with live Docker PostgreSQL:
   - `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (25/25 passed).
   - `bun install --frozen-lockfile`, `bun run build`, `bun run typecheck`, `bun run lint` (36 files, 0 issues), `packages/native build:release`.
   - Vitest 12/12 files (74/74 tests), E2E rerun 7/7 files (34/34 tests).
   - Consumer smoke: 3 tarballs and 2 binding diagnostics passed; `Node v24.22.3` and `Bun 1.5.0` both reported `GET 200 POST 201 shutdown OK`.

## Remaining blockers / follow-ups

- No Phase 3 blockers. PR opened against `main` (unmerged as instructed).
- Multi-profile (profiles 0–5) and database-backed cost matrices remain future work outside
  Phase 3 scope and are explicitly not claimed in `README.md` or `docs/`.
