# NestJX Dual-Mode Phase 1

STATUS: DONE

## Review baseline

- Branch `feat/core-decoupling` started at `1471b2e9f9d699e52998810a5a583e98ceda0ce7` on `main`.
- A complete clone of `iarley0/NestJX` supplied both JavaScript packages. The original
  checkout was preserved separately. All ten files passed `sha256sum --check SHA256SUMS`
  before reapplication, and the pre-edit crate sources matched the clone.
- The workspace stayed at 0.6.0. `cargo tree --offline -p nestjx-http` regenerated
  the lockfile for the new local dependency. No third-party dependency versions changed.

## Files changed

- `Cargo.toml` and `Cargo.lock` add only the local edge crate and dependency links.
- `crates/nestjx-core/src/lib.rs` adds metadata, HTTP aliases and edge counters.
- `crates/nestjx-router/src/lib.rs` stores and returns metadata with each match.
- `crates/nestjx-edge/Cargo.toml` and `crates/nestjx-edge/src/lib.rs` define the new crate and unit tests.
- `crates/nestjx-http/Cargo.toml`, `crates/nestjx-http/src/lib.rs` and
  `crates/nestjx-http/tests/server.rs` integrate and test the pipeline.
- `.agent/handoffs/phase-1.md` records this review. No NAPI source changes.

## Public contracts and decisions

- `RouteMeta` has `auth`, `rate_limit` and `compression` as `Option<bool>` and `cache_ttl_ms`
  as `Option<u64>`. All default to None. Phase 1 carries these values without enforcing policies.
- `Router::register_with_meta(method, pattern, meta)` supplies `RouteMatch.meta`.
  `register` and unmatched dispatch use defaults. External RouteMatch literals now need meta.
- `HttpRequest` aliases `Request` and `HttpResponse` aliases `ServerResponse` for buffered and streaming bodies.
- `EdgeLayer: Send + Sync` takes a mutable request and route metadata in `on_request`.
  `EdgeDecision::Continue` advances. `ShortCircuit(HttpResponse)` stops immediately.
  The default `on_response` is a no-op.
- `EdgePipeline::default()` is empty. `push(name, layer)` registers layers in request order.
  The first short circuit skips remaining layers, handler and response hooks.
  Successful dispatch unwinds response hooks in reverse order before compression.
  Only nonempty pipelines retain a cloned request for response hooks. Bytes shares the body.
- `Server::bind_with_pipeline(address, config, tls, router, pipeline, handler)` opts in.
  Existing entry points use the empty pipeline. Size limits and validation precede hooks.
  Short circuits retain HTTP response handling, request ID, latency and status accounting.
- `Metrics::edge_short_circuits` counts by static registration name. Duplicate names aggregate.
  `Metrics::edge_prometheus()` returns Prometheus text for
  `nestjx_edge_short_circuit_total{layer="..."}`. The JS exporter was outside scope.
- The existing `ResponseStream.closed_by_js` atomic remains for NAPI struct literals.
  Renaming that public field would require a non-import NAPI change.

## Commands and results

The rerun used Rust 1.100.1, Node 24.24.0 and pinned Bun 1.4.5.
The following commands reproduce the temporary Linux x64 runtime setup.

```bash
runtimes=$(mktemp -d)
npm install --prefix "$runtimes"/bun145 --no-audit --no-fund --ignore-scripts --no-save @oven/bun-linux-x64@1.4.5
npm install --prefix "$runtimes"/node24 --no-audit --no-fund --ignore-scripts --no-save node-linux-x64@24.24.0
export PATH="$runtimes"/node24/node_modules/node-linux-x64/bin:$PATH
export PATH="$runtimes"/bun145/node_modules/@oven/bun-linux-x64/bin:$PATH
```

### Required gates in execution order

1. `cargo fmt --check` passed.
2. `cargo clippy --workspace --all-targets -- -D warnings` passed.
3. `cargo test --workspace` passed 22 tests with zero failures.
   The two edge tests check request order, reverse response order and early termination.
   The real HTTP test checks 401 without dispatch, 200 with both hooks, request ID,
   latency and per-layer counters of 1 and 0.
4. `bun run ci:local` passed (exit 0). Docker PostgreSQL reached healthy and was removed after CI.
   Frozen install, debug and release addon builds, TypeScript build and typecheck, and Biome lint passed.
   Vitest passed 65/65 tests across 11 files and the dedicated E2E rerun passed 27/27 across 6 files.
   Three tarballs and both binding diagnostics passed. The consumer reported GET 200 POST 201
   shutdown OK on Node v24.24.0 and Bun 1.4.5. Both processes exited normally.

### Additional evidence

- `cargo tree -p nestjx-http` and `cargo tree -p nestjx-core -p nestjx-router -p nestjx-http -p nestjx-edge`
  succeeded with zero case-insensitive matches for napi.
- `graphify update .` succeeded. Graphify get_node found EdgePipeline at crates/nestjx-edge/src/lib.rs.
- `git diff --check` passed. `git status --short --branch -uall` showed only the ten files above.
  `git diff --exit-code -- crates/nestjx-napi packages` passed.

## Review notes

- No remaining Phase 1 gate blockers on Node 24.24.0.
- First attempt on Node 24.22.3 and Bun 1.4.5 passed gates 1–3 and both Vitest runs.
  The Node consumer printed GET 200 POST 201 shutdown OK but stayed alive.
  The consumer was terminated after 101s. The first CI attempt exited 143 and Docker cleaned up.
- On an isolated copy of that consumer, `timeout 25s <runtime> consumer.mjs` exited 0 on
  Node 24.24.0, Node 22.24.0 and Bun 1.4.5. Node 24.22.2 and Node 26.15.1 logged
  successful HTTP checks but timed out (124). These results describe individual runs.
- The direct addon probe below timed out after assertions and stop() on Node 24.22.3 (124).
  The same symptom appeared on pre-edit and patched sources in the original 0.5.0 directory.
  It exited 0 on Node 24.24.0 without forced GC.
- Rust provides the counter text. The TypeScript Prometheus formatter and NAPI metrics
  object were outside the permitted edits. No JavaScript metric export is claimed.
- Independent review found no blocking issues. Later phases remain outside this change.

### Supplemental probe using the built native binary

```bash
timeout 15s node --input-type=module <<'JS'
import { strict as assert } from 'node:assert'
import { createRequire } from 'node:module'
const addon = createRequire(import.meta.url)('./packages/native/nestjx.linux-x64-gnu.node')
let calls = 0
const server = await addon.listen('127.0.0.1', 0, {}, [{ method: 'GET', path: '/users/{id}' }],
  (req, reply) => { calls++; reply.finish(200, [], Buffer.from(req.params.id)) }, () => {})
try {
  const base = 'http://127.0.0.1:' + server.port
  const res = await fetch(base + '/users/42', { headers: { 'x-request-id': 'test' } })
  assert.equal(res.status, 200)
  assert.equal(res.headers.get('x-request-id'), 'test')
  assert.equal(await res.text(), '42')
  assert.equal((await fetch(base + '/missing')).status, 404)
  assert.equal(calls, 1)
  assert.equal(server.metrics().totalRequests, 2)
} finally { await server.stop() }
console.log('addon HTTP smoke passed')
JS
```
