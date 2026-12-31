# Changelog

## [0.7.1](https://github.com/iarley0/NestJX/compare/v0.7.0...v0.7.1) (2026-12-31)


### Bug Fixes

* **build:** remove machine-local cargo target-dir ([612cebc](https://github.com/iarley0/NestJX/commit/612cebc338dbe0d7bd8c75e621e5fc76db1329c7))

## [0.7.0](https://github.com/iarley0/NestJX/compare/v0.6.0...v0.7.0) (2026-12-23)


### Features

* add cost-efficiency benchmark results (4-tier data) ([91f82ba](https://github.com/iarley0/NestJX/commit/91f82ba014946e55fe6a9e1b89e222ad4472d1d4))
* **cli,bench:** add nestjx CLI and native Rust benchmark harness ([cf0fa2d](https://github.com/iarley0/NestJX/commit/cf0fa2d030ce3fb71d5e415a5bd60e9ebb0eb729))
* **cli,bench:** Phase 5 CLI and four-tier ladder benchmarks ([0fefff6](https://github.com/iarley0/NestJX/commit/0fefff64d477cb8633ed688a1b29f88e693cd5db))
* **edge:** offload JWT verification, rate limiting and public response caching (Phase 2) ([dc8e8cc](https://github.com/iarley0/NestJX/commit/dc8e8cc8ed58e429f9c3094ab31d0280e279cc6c))
* **edge:** verify JWTs, rate limit and cache public responses in Rust ([7e40cf3](https://github.com/iarley0/NestJX/commit/7e40cf3783b167ca962b67ed653d11d534884f2e))
* **http:** add an opt-in Rust edge pipeline and route metadata ([8985028](https://github.com/iarley0/NestJX/commit/898502858a0f0e49bb90c4c1ed5953262cb7fa73))
* **http:** add route metadata and a Rust edge pipeline (Phase 1) ([fe8ba61](https://github.com/iarley0/NestJX/commit/fe8ba61ac096e094c57b812f3e768cca750ef22f))
* **native:** implement Phase 4 pure-Rust NestJX framework crates and example ([61502cf](https://github.com/iarley0/NestJX/commit/61502cf809f628c5b64f4c1a6add2fef0d71d3d5))
* **native:** Phase 4 pure-Rust NestJX framework crates and example ([3b8fa21](https://github.com/iarley0/NestJX/commit/3b8fa212d11a2790f6adcbe1de0ce9adf56d3f71))


### Bug Fixes

* **bench,cli,docs:** address PR [#17](https://github.com/iarley0/NestJX/issues/17) independent review findings ([32ce397](https://github.com/iarley0/NestJX/commit/32ce397bafb6d9e6ba81cd7278d8e3368bbcc113))


### Performance Improvements

* **benchmarks:** 30s SLO-ramp edge-offload benchmarks and evidence-backed README ([a1f1614](https://github.com/iarley0/NestJX/commit/a1f1614c66a51c3b9d7daea89a6531c5780b2e74))
* **benchmarks:** add SLO ramp and edge-offload comparison to cost-efficiency suite ([0977772](https://github.com/iarley0/NestJX/commit/09777726276bee6cc0f14163f0b4631781277012))
* **benchmarks:** record reproducible 30s edge-offload results ([9ea880d](https://github.com/iarley0/NestJX/commit/9ea880d430c2dca0ba0b41fb12c3075fb9107a3a))
* **benchmarks:** replace /json results with zero-error SLO run ([880a051](https://github.com/iarley0/NestJX/commit/880a05110c84fdf6334ee4c5a845a0630bea138e))
* **benchmarks:** require zero errors and timeouts for passing SLO runs ([e991d26](https://github.com/iarley0/NestJX/commit/e991d2609a1e8ce5ef29be4da66c8bba4de52b1a))
* **http:** use zlib-rs gzip backend and preallocate compression buffers ([96b221c](https://github.com/iarley0/NestJX/commit/96b221c047a8f48aef02ad75fdd28ba98f235e8f))

## [0.6.0](https://github.com/iarley0/NestJX/compare/v0.5.0...v0.6.0) (2026-12-21)


### Features

* **benchmarks:** add cgroup cost comparison suite ([dbb7a72](https://github.com/iarley0/NestJX/commit/dbb7a72cd113cd535f777721721513ff48eb0cd6))
* harden native lifecycle and release checks ([7a2a906](https://github.com/iarley0/NestJX/commit/7a2a906bc1cf9aec69807a1f7eb89dfdcad18782))
* harden native runtime, expand NestJS compatibility and validate release readiness ([77a5563](https://github.com/iarley0/NestJX/commit/77a55633cd4976cbf7486092d885e952a735d434))

## [0.5.0](https://github.com/iarley0/NestJX/compare/v0.1.0-rc.2...v0.5.0) (2026-12-19)

### Ecosystem compatibility and resource controls

- Added opt-in native gzip, Brotli and Zstandard compression for buffered responses, including weighted `Accept-Encoding` negotiation, updated content length, `Vary`, and exclusions for streaming and pre-compressed media.
- Added bounded multipart form parsing with explicit file/field limits and the overall body-size cap. Parsed files are exposed on the Rust request; Express Multer interceptors remain unsupported.
- Added `@nestjs/swagger` support for OpenAPI documents and Swagger UI assets without an Express/Fastify adapter.
- Bumped `BINDING_VERSION` to `4` so older native binaries cannot silently ignore compression options.

### Bounded response streaming and observability

- Added bounded response streaming over HTTP/1.1, HTTPS and HTTP/2 using a bounded Tokio channel (`streamChannelCapacity`, default `16`) with backpressure, disconnect cancellation, and graceful shutdown draining.
- Added NestJS `StreamableFile` support and `@Sse()` Server-Sent Events with standard framing, immediate flushing, and teardown on disconnect or shutdown.
- Added configurable `x-request-id` propagation/generation, structured Rust `tracing`, runtime metrics, and Prometheus output through `adapter.getMetrics()` and `adapter.getPrometheusMetrics()`.
- Bumped `BINDING_VERSION` to `3` for streaming and observability. Rebuild the native addon and JS wrappers together.

### TLS, HTTP/2 and shutdown

- Added optional native TLS via rustls, PEM files or in-memory credentials, and ALPN negotiation for HTTP/1.1 and HTTP/2.
- Added opt-in HTTP/2 and prior-knowledge h2c with per-connection stream limits, shared request permits, body limits and timeouts.
- Added a separate `shutdownTimeout` for HTTP/1.1 keep-alive shutdown and HTTP/2 GOAWAY, including forced cleanup of stalled requests.
- Updated the native binding version to prevent older addons from silently ignoring TLS options.

### Release engineering

- Synchronized package and workspace crate versions at `0.5.0`, including the Bun and Cargo lockfiles.

## [Unreleased]

## [0.1.0-rc.2](https://github.com/iarley0/NestJX/compare/v0.1.0-rc.1...v0.1.0-rc.2) (2026-12-19)


### Features

* **release:** automate package version bumps ([#3](https://github.com/iarley0/NestJX/issues/3)) ([57a5879](https://github.com/iarley0/NestJX/commit/57a5879659a3d42a9ad40a625cba78371621f3f4))

## v0.1.0-rc.1

### Verified locally on Linux x64 GNU

- REST CRUD with DTO validation, route and query parameters, a global prefix, response headers, 204 deletes and Nest exceptions.
- Public and protected routes with signed bearer tokens, a Nest guard, role metadata and concurrent request contexts. PostgreSQL 17.12 HTTP tests exercised inserts, reads and cleanup through `pg`.
- Constructor validation for all four [adapter limits](docs/configuration.md). HTTP tests cover overload, timeouts and body limits.
- Release-mode NAPI-RS packaging and a clean [external install](docs/migration.md) of the three local tarballs. Node 24.22.2 and Bun 1.4.5 served GET and JSON POST and shut down. Missing and incompatible bindings failed with platform-specific instructions.

### Phase 7 benchmark highlights

[Four paired rounds](benchmarks/results/alternating-phase7.json) alternated baseline and optimized release builds. At 64 connections, median expected-status responses per second rose from 44,811 to 50,950 for GET /json (+13.7%), 37,685 to 42,346 for POST /echo (+12.4%) and 30,117 to 34,986 for GET /exception (+16.2%, expected HTTP 400). The 24 samples had zero errors and timeouts.

The [recorded environment](benchmarks/results/optimized-phase7.json) was Linux x64 7.3.6-17-omarchy, AMD Ryzen 7 5700G, 16 logical CPUs, Node 24.22.2, Bun 1.4.5, NestJS 12.7.2 and Rust 1.100.1. The [methodology](docs/benchmarks.md) used oha 1.17.0, four workers, 3 s warm-up, 10 s measured windows, 2 s client timeout, HTTP/1.1 keep-alive and 256 request permits (default 128). Closed-loop traffic shared the host with the server and excluded TLS and databases. These historical results do not establish production capacity. See [analysis](docs/performance.md).

### Limitations and release checks

WebSockets, Unix sockets, Express Multer interceptors and APIs requiring a Node `net.Server` are [unsupported](docs/compatibility.md).

The local suite also passed on Linux x64 musl in Alpine, including PostgreSQL. Docker consumer tests passed on Linux x64 and emulated ARM64 with both glibc and musl, using Node 22.24.0, 24.24.0, 26.15.1 and Bun 1.4.5. Hosted Actions native-runner results for this release have not been confirmed; native ARM64, macOS ARM64 and x64, and Windows x64 verification remain pending.

The local dry run checked all nine archives, including cross-linked binaries for packaging inspection. The release workflow now checks exact file lists, READMEs, licenses, platform metadata and dependency versions. Registry installation remains unverified.
