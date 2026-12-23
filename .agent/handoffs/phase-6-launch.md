# Phase 6 Launch Handoff — Clean Post-`zlib-rs` Benchmarks, README, Release Size

- **Branch:** `docs/launch-readme-and-edge-bench` (from `origin/main` at `91f82ba014946e55fe6a9e1b89e222ad4472d1d4`)
- **Performance base:** commit `96b221c` (`perf(http): use zlib-rs gzip backend and preallocate compression buffers`). All four benchmark JSONs were produced at `96b221c` or a descendant with no source changes under `crates/`, `packages/`, `examples/`, or `benchmarks/` (only benchmark-result commits).
- **Scope:** added one new benchmark JSON, updated `README.md`, added this handoff. No changes to `crates/`, `packages/`, existing benchmark JSONs, or harness code.

## Final clean Phase 6 JSONs (profile 2: 1 vCPU / 256 MiB, 5 s warmup, 30 s × 3 reps, strict SLO)

All use `nestjs-express`, `nestjs-fastify`, `nestjx`, `nestjx-native`, `p95 <= 50 ms`, `p99 <= 100 ms`, `max_error_rate: 0`.

| Scenario | File | `sourceCommit` | `workingTreeDirty` | Passed / total load samples |
| --- | --- | --- | --- | --- |
| `/json` | `benchmarks/results/cost-efficiency-20261223T001112286007Z.json` | `96b221c047a8f48aef02ad75fdd28ba98f235e8f` | `false` | 46/51 |
| `/validate` | `benchmarks/results/cost-efficiency-20261223T004527995370Z.json` | `f843413c2c0fc11763ea998250984dc1cf9997f2` | `false` | 43/51 |
| `compression` (gzip L5) | `benchmarks/results/cost-efficiency-20261223T012659638574Z.json` | `d4a53f1a8d87daf08e24ae308ae733f0396164b9` | `false` | 63/66 |
| `edge-offload` (gzip + br L5) | `benchmarks/results/cost-efficiency-20261223T195857250308Z.json` | `91f82ba014946e55fe6a9e1b89e222ad4472d1d4` | `false` | 99/120 |

`edge-offload` was run with `--adapters nestjs-express nestjs-fastify nestjx nestjx-native --profiles 2 --scenarios edge-offload --compression-levels 5 --encodings gzip br --rates 400 800 1200 1600 2000 2400 3200 4000 --warmup 5 --duration 30 --repetitions 3 --slo-p95 50 --slo-p99 100 --max-error-rate 0` without `--skip-build` (`skip_build: false` in JSON). Every passing sample recorded 0 unexpected errors, 0 timeouts, and no OOM.

## `edge-offload` results (medians at highest all-pass rate)

| Adapter | gzip max RPS | gzip p95 / p99 (ms) | gzip peak mem (MiB) | gzip CPU (s/1M) | br max RPS | br p95 / p99 (ms) | br peak mem (MiB) | br CPU (s/1M) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `nestjs-express` | 800 | 0.92 / 1.59 | 79.6 | 853.2 | 800 | 0.99 / 2.03 | 109.8 | 961.7 |
| `nestjs-fastify` | 1,600 | 13.74 / 38.22 | 108.6 | 499.5 | 1,200 | 15.85 / 31.94 | 95.5 | 632.7 |
| `nestjx` | 2,000 | 6.25 / 18.03 | 135.3 | 479.0 | 1,200 | 0.85 / 1.19 | 72.7 | 676.0 |
| `nestjx-native` | 4,000+ (censored) | 1.19 / 1.41 | 48.2 | 169.6 | 2,400 | 1.41 / 1.75 | 19.6 | 343.8 |

- Compression evidence: identity 25,122 B; gzip L5 2,699 B (Express/Fastify) and 2,930 B (NestJX/native); Brotli L5 1,704 B all four.
- Next-step failures: Express gzip 1,200 0/3 latency; Express br 1,200 0/3 (two connection-refused, one OOM kill); Fastify gzip 2,000 and br 1,600 0/3 timeouts; NestJX gzip 2,400 and br 1,600 0/3 errors + p95/p99 breach (no timeouts/OOM); native br 3,200 0/3 latency only (0 errors/timeouts).

## Release binary size (Linux x64)

- Command: `cargo build --release --locked -p native-rest-api`
- Path: `target/release/native-rest-api`
- Size: **7,822,032 bytes (7.46 MiB)**; `file` reports ELF 64-bit x86-64 dynamically linked, not stripped.

## README changes

- Replaced the opening with the two-mode overview over the shared Rust HTTP/Edge engine, with an Offload mode (`RustAdapter` + `edge`) snippet, a Native mode (`nestjx-native` + `nestjx-cli`) controller snippet, `nestjx new` / `dev` / `build` commands, and the measured release binary size.
- Replaced the Phase 5 four-tier comparison and dirty-tree caveats with the clean **Phase 6 four-tier comparison** covering all four JSONs above; all table cells and prose counts were programmatically checked against the JSON records.

## Gates (run in order after changes)

1. Four referenced JSONs have `workingTreeDirty: false` — PASS (script check over the four README Phase 6 links).
2. `git diff --exit-code -- crates packages` — exit 0; `git diff --cached --exit-code -- crates packages` — exit 0.
3. `bun run ci:local` — exit 0: Cargo fmt, locked clippy (0 warnings), locked Rust tests; frozen Bun install; builds, typecheck, lint (36 files, 0 issues); Vitest 12 files / 74 tests; E2E 7 files / 34 tests; consumer smoke (3 tarballs verified, binding diagnostics, Node v24.22.3 and Bun 1.5.0 `GET 200 POST 201 shutdown OK`); temporary PostgreSQL container cleaned up.
4. `git diff --check` — exit 0.
