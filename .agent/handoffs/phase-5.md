# Phase 5 Handoff — CLI & Four-Tier Ladder Benchmarks

- **Branch:** `feat/cli-and-ladder-bench`
- **Base commit:** `cf0fa2d030ce3fb71d5e415a5bd60e9ebb0eb729` (`feat(cli,bench): add nestjx CLI and native Rust benchmark harness`)

## Verified Benchmark JSONs (Profile 2: 1 vCPU / 256 MiB)

| Scenario | File | Duration × Reps | Notes |
| --- | --- | --- | --- |
| `json` | `benchmarks/results/cost-efficiency-20261222T190314611598Z.json` | 30 s × 3 | 33/42 passed; `nestjx-native` passed 3/3 at 24k and jumped straight to 80k (1/3 passed, 0 errors/timeouts, avg p99 2,636.93 ms) |
| `validate` | `benchmarks/results/cost-efficiency-20261222T190955654153Z.json` | 10 s × 2 | `nestjs-express` 1/2 at 4k, `nestjx` 0/2 at 4k, `nestjs-fastify` 8k max, `nestjx-native` 20k+ (right-censored) |
| `compression` (gzip L5) | `benchmarks/results/cost-efficiency-20261222T191933190368Z.json` | 10 s × 2 | `nestjs-express` 400, `nestjs-fastify` 1,200, `nestjx` 2,000, `nestjx-native` 2,400+ (right-censored) |
| `edge-offload` (gzip + br L5) | `benchmarks/results/cost-efficiency-20261222T193618933590Z.json` | 10 s × 2 | gzip: express 800, fastify 1,600, nestjx 1,600, native 1,200 (1/2 at 1,600); br: express 800, fastify 1,200, nestjx 400 (1/2 at 800), native 2,400+ (right-censored) |

## Docs Updated

- `README.md`: added **Phase 5 four-tier comparison (`nestjx-native`, 1 vCPU / 256 MiB)** backed exclusively by the four JSON files above, explicitly calling out the `24k → 80k` native rate-ladder jump.

## Follow-ups & Risks

- The `/json` rate ladder jumped directly from `24,000` to `80,000` RPS for `nestjx-native`; intermediate steps (`32k`, `48k`, `64k`) are recommended in a future run to pinpoint the exact native ceiling.
- `validate`, `compression` (gzip), and `edge-offload` (gzip + br) were run at 10 s × 2 reps to finish Phase 5 promptly; re-running at 30 s × 3 reps with higher upper bounds for `nestjx-native` would remove the right-censoring on `validate` (20k+), `compression` gzip (2,400+), and `edge-offload` br (2,400+).
- Three of the four Phase 5 JSONs record `workingTreeDirty=true` despite identical source/binary hashes.
- `/json` used a 5 s warmup, while `validate`, `compression`, and `edge-offload` used a 3 s warmup (vs. 5 s in Phase 3), and `edge-offload` used 10 s × 2 reps (vs. 30 s × 3 reps in prior runs), increasing variability.
- `/validate` starts at 4,000 RPS, leaving lower ceilings for `nestjs-express` and `nestjx` unresolved.
- On `/json`, `nestjx-native` at 80,000 RPS attained only 58,993 RPS in rep 3; the 2,636.93 ms p99 is a mean across reps rather than a median.
- `nestjs-node` is excluded from the Phase 5 four-tier comparison.
- Non-blocking LOW note: `nestjx build`/`dev` assume standard Cargo target paths (`target/debug` or `target/release`).
