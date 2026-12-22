# NestJX Dual-Mode Phase 4

STATUS: DONE

## Scope and baseline

- Branch `feat/native-rust-framework` starts from `main` at
  `a1f1614c66a51c3b9d7daea89a6531c5780b2e74` (PR #15 merge commit).
- Existing core crates (`crates/nestjx-{core,router,http,edge,napi}`), `packages/*`, and
  `package.json` are completely untouched.
- Zero `napi`, `napi-derive`, or `nestjx-napi` dependencies exist anywhere outside
  `crates/nestjx-napi`.

## Files and crates added / changed

- `Cargo.toml`, `Cargo.lock`: added `"examples/native-rest-api"` to workspace members,
  declared workspace dependencies for Phase 4 crates, and kept `Cargo.lock` synced for
  `--locked` builds.
- `crates/nestjx-di` (`Cargo.toml`, `src/lib.rs`): `AppContainer`, `ContainerBuilder`,
  `Injectable`, `Provider`, `Module`, `Dependency`, `DiError`; deterministic topological
  boot resolution (`TypeId` + `Arc<T>`), duplicate rejection, missing-dependency errors,
  3-color DFS cycle detection (including self-cycles), idempotent diamond module imports,
  test instance overrides, and typed container extensions.
- `crates/nestjx-macros` (`Cargo.toml`, `src/lib.rs`): proc-macro crate providing
  `#[injectable]` (`Arc<T>` auto-injection + `Default` / `#[inject(default)]`),
  `#[controller("/prefix")]` (single-pass `impl` expansion with `#[get]`, `#[post]`,
  `#[put]`, `#[delete]`, `#[patch]`, `#[head]`, `#[http_code]`, `#[header]`, `#[edge]`,
  `#[openapi]`), `#[module(imports, providers, controllers)]`, and
  `#[derive(OpenApiSchema)]`. Emits zero `.unwrap()`, `.expect()`, `panic!`, `#[allow]`,
  or raw `bool` function parameters.
- `crates/nestjx-native` (`Cargo.toml`, `src/{lib,app,error,extract,openapi,response}.rs`,
  `tests/integration.rs`):
  - `NestJxApp` / `RunningApp` integrating `nestjx-http`, `nestjx-router`, `nestjx-edge`,
    and `nestjx-di` via `Server::bind_with_pipeline`.
  - Extractors (`FromRequestParts` / `FromRequest`): `Path<T>` (RFC 3986 percent-decoding
    for scalars and structs, 400 on malformed escapes/non-numeric ints), `Query<T>` (strict
    duplicate-key 400 for scalars, `Vec<T>` for repeated keys, `+`-as-space), `Json<T>`
    (JSON `Content-Type` check, `serde_json` + `Validate`, 400 on invalid/unknown fields),
    and `AuthClaims<T>` (`base64::URL_SAFE_NO_PAD` decoding of `x-nestjx-auth-claims`).
  - Typed `HttpError` (NestJS JSON `{ statusCode, message, error }`, never exposes internal
    stack traces) and `IntoResponse` implementations.
  - Full `nestjx-edge` pipeline assembly (`rate_limit`, `jwt`, `cache`, plus custom layers
    and `nestjx-http` compression) with startup policy validation.
  - Built-in OpenAPI `3.1.0` generator at `GET /docs/openapi.json` and Swagger UI HTML at
    `GET /docs`, both explicitly registered with `RouteMeta { auth: Some(false), .. }`.
- `examples/native-rest-api` (`Cargo.toml`, `src/{lib,main}.rs`, `tests/crud_parity.rs`):
  1-to-1 CRUD parity with `examples/rest-api` (`/api/items`, 201 + `X-Resource-Type: item`,
  `?search=` unfiltered vs `?search=a&search=b` 400 `"Provide only one search term"`,
  `deny_unknown_fields` + 1..=80 name validation, 404 `"Item not found"`, 204 DELETE),
  `/docs` + `/docs/openapi.json`, optional `nestjx-edge` (JWT, rate-limit, cache,
  compression), and standalone Linux binary (`target/release/native-rest-api`).
- `.agent/handoffs/phase-4.md`: this handoff.

## Verification commands and results

1. `cargo fmt --check` -> exit 0.
2. `cargo clippy --locked --workspace --all-targets -- -D warnings` -> exit 0 (0 warnings).
3. `cargo test --locked --workspace` -> exit 0 (37/37 passed: `native-rest-api` 2,
   `nestjx-core` 3, `nestjx-di` 6, `nestjx-edge` 5, `nestjx-http` 15, `nestjx-native` 4,
   `nestjx-router` 2).
4. `cargo build --release --locked -p native-rest-api` -> exit 0; produced single ELF
   x86-64 binary `target/release/native-rest-api` (7.5 MiB); `ldd` confirms only standard
   system libs (`libgcc_s`, `libm`, `libc`, `ld-linux`) with zero Node/V8 linkage.
5. `cargo tree --locked -p nestjx-di -p nestjx-macros -p nestjx-native -p native-rest-api | grep -i napi`
   -> 0 matches.
6. `bun run ci:local` -> exit 0 (2m15s) with live Docker PostgreSQL:
   - Rust fmt, `--locked` clippy, and `--locked` tests (37/37).
   - `bun install --frozen-lockfile` (no changes), `bun run build`, `bun run typecheck`,
     `bun run lint` (36 files, 0 issues), `packages/native build:release`.
   - Vitest 12/12 files (74/74 tests), E2E 7/7 files (34/34 tests).
   - Consumer smoke: 3 tarballs and 2 binding diagnostics passed; `Node v24.22.3` and
     `Bun 1.5.0` both reported `GET 200 POST 201 shutdown OK`.

## Notes and follow-ups

- `package.json` did not require modification: `bun install --frozen-lockfile` and
  `bun run lint` both passed cleanly with the Rust-only `examples/native-rest-api` directory.
- No Phase 4 blockers remain. PR opened against `main` (unmerged as instructed).
