# NestJX Dual-Mode Phase 2

STATUS: DONE

## Scope

Branch `feat/rust-edge-offload` starts from `fe8ba61ac096e094c57b812f3e768cca750ef22f`,
the merge of Phase 1 into main. The existing server entry points and JS options remain valid.

- `crates/nestjx-edge/Cargo.toml` and `src/{lib,auth,rate,cache}.rs` implement the three
  layers and their tests. `Cargo.lock` records the dependency graph required by locked CI.
- `crates/nestjx-http/src/lib.rs` strips reserved headers before request ID handling
  and transfers the rate limit remaining count to each response after caching.
- `crates/nestjx-napi/{Cargo.toml,src/lib.rs}` configures the router, pipeline and metrics.
- `packages/native/src/index.ts` and `test/{http,options}.test.ts` validate typed
  options and test header stripping and startup errors.
- `packages/platform-rust/src/{index,http}.ts` and `README.md` expose route metadata,
  verified claims and counters, and explain when to use public caching.
- `examples/authentication/src/{app.module,main}.ts` and `test/http.test.ts` use native
  authentication with Nest guards for roles. Tokens now use JWT claims and a shared
  AUTH_SECRET must contain at least 32 bytes for HS256.
- `tests/e2e/edge.test.ts` exercises the compiled addon through Nest.
- `.agent/handoffs/phase-2.md` is this handoff.

## Contracts for the next phase

- Set `edge: { rateLimit?, jwt?, cache? }` on RustAdapter. The method decorator
  `@Edge({ auth?, rateLimit?, cacheTtlMs? })` is copied to implicit HEAD registrations.
  Existing apps have no layers by default. The binding version is 5, so rebuild
  the native package and do not mix it with older binaries.
- `RateLimitLayer` uses `{ capacity, refillPerSecond }` and monotonic token accounting.
  One server-wide bucket is shared by default. Method and route-pattern overrides
  replace that bucket. No unbounded key creation from clients. A denial returns
  429, Retry-After and zero remaining. Allowed requests carry the remaining count
  even on JWT rejection and cache hits.
- `JwtAuthLayer` checks Bearer tokens against one configured algorithm, key, issuer
  and audience. It verifies expiration and checks nbf when present. HS256 uses a
  secret and RS256 and EdDSA use public PEMs. JWT defaults to required when configured.
  Public methods opt out with `auth: false`. Invalid tokens on protected routes get
  401. Signed payloads travel as base64url in the sanitized x-nestjx-auth-claims
  header. Nest guards can read `RustRequest.authClaims`.
- `ResponseCacheLayer` requires `cache.maxBytes` plus a route TTL. Only opt in
  public responses that can skip all JS middleware and guards. Buffered GET and HEAD
  200s are isolated by method, host, path, query and Accept-Encoding. Requests with
  authorization or cookies bypass caching, as do streams and Set-Cookie responses.
  Per-process FIFO eviction bounds accounted keys, headers, bodies and entry sizes.
  Allocator and map overhead are outside that budget. Response headers indicate
  HIT or MISS on eligible requests. Compression runs after caching.
- Use `adapter.getMetrics().edgeShortCircuits` or `nestjx_edge_short_circuit_total`
  with labels `rate_limit`, `jwt`, `cache`. No benchmark claims in this phase.

## Verification

Linux x64, Rust 1.100.1, Node 24.24.0, Bun 1.4.5. The runtime versions match the
successful Phase 1 rerun. The earlier Node 24.22.3 shutdown issue was not targeted.

1. `cargo fmt --check` passed without output.
2. `cargo clippy --workspace --all-targets -- -D warnings` passed without warnings.
3. `cargo test --workspace` passed 25 tests, zero failures.
4. `bun run ci:local` passed with PostgreSQL healthy. Debug and release addons, all TS
   builds, typecheck and lint passed. Vitest reported 74/74 across 12 files and
   the separate E2E rerun reported 34/34 across 7 files. All three tarballs and
   both binding diagnostics passed. Node 24.24.0 and Bun 1.4.5 each reported
   GET 200 POST 201 shutdown OK. The database container and network were removed.

`cargo tree --locked -p nestjx-core -p nestjx-edge -p nestjx-router -p nestjx-http`
returned zero matches for napi. `git diff --check` passed.

The real HTTP tests counted JS middleware and controller calls. Rejected JWTs, a
rate-limited request and a cache hit added zero calls. The suite also exercised
HS256, RS256, EdDSA, mismatched algorithms, issuer, audience, nbf, expiration,
untrusted headers, automatic HEAD, request IDs, TTL expiry and cookie isolation.
Rust tests covered invalid signatures, burst and refill behavior and FIFO eviction.
