# Changelog

## [0.5.0](https://github.com/iarley0/NestJX/compare/v0.5.0...v0.5.0) (2026-12-19)


### Features

* **release:** automate package version bumps ([#3](https://github.com/iarley0/NestJX/issues/3)) ([57a5879](https://github.com/iarley0/NestJX/commit/57a5879659a3d42a9ad40a625cba78371621f3f4))
* **release:** prepare stable v0.5.0 ([3d2614d](https://github.com/iarley0/NestJX/commit/3d2614de187e02c01721004d76a917b169dfb00c))
* **release:** prepare stable v0.5.0 ([fd2edc6](https://github.com/iarley0/NestJX/commit/fd2edc679877ed36daeac29d1a30f9f9af1b9740))


### Bug Fixes

* **release:** sync Cargo workspace lockfile ([6e6a554](https://github.com/iarley0/NestJX/commit/6e6a55407659a762a0bcc7a4b615ac2e20b381f4))
* **release:** sync Cargo workspace lockfile ([6be7b4f](https://github.com/iarley0/NestJX/commit/6be7b4fab91ff39ea7b7154cd3d37da5208a1e06))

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
