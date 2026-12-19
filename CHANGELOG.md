# Changelog

## Unreleased — v0.5.0

### Ecosystem compatibility

- Added opt-in native gzip, Brotli and Zstandard response compression for buffered responses, with weighted `Accept-Encoding` negotiation, content-length updates, `Vary`, and exclusions for streaming and pre-compressed media.
- Added bounded multipart form parsing behind explicit file/field limits and the existing overall body limit. Parsed files are exposed through the Rust request object; Express Multer interceptors remain unsupported.
- Added `@nestjs/swagger` integration for OpenAPI documents and Swagger UI static assets without an Express/Fastify adapter.
- Added workflow concurrency cancellation, docs-only CI path ignores, and tag-gated cross-platform CI. No package was published.
- Bumped `BINDING_VERSION` to `4` so older native binaries cannot silently ignore the added compression options.

### Part 2 — Bounded Response Streaming & Production Observability

- Added bounded response streaming over HTTP/1.1, HTTPS and HTTP/2 using a bounded Tokio channel (`streamChannelCapacity`, default `16`) with backpressure, prompt HTTP/1.1 and HTTP/2 `RST_STREAM` disconnect cancellation, and graceful shutdown draining/teardown while preserving the buffered fast path untouched.
- Added native NestJS `StreamableFile` streaming (`Content-Type`, `Content-Disposition`, `Content-Length`, custom headers such as `ETag`, `HEAD` and error handling) and `@Sse()` Server-Sent Events (`Observable<MessageEvent>`, `text/event-stream`, `Cache-Control: no-cache`, immediate flushing, standard SSE framing and RxJS `finalize` teardown on disconnect/shutdown).
- Added configurable `x-request-id` propagation/generation (`requestId` option), structured Rust `tracing` instrumentation across accept/TLS/HTTP2/dispatch/overload/timeout/stream/shutdown lifecycles, expanded atomic runtime metrics (`activeConnections`, `activeRequests`, `activeStreams`, `totalRequests`, `totalResponses2xx/3xx/4xx/5xx`, `totalErrors`, `totalTimeouts`, `totalRejectedOverload`, `totalStreamDisconnects`, cumulative latency buckets), and `adapter.getMetrics()` / `adapter.getPrometheusMetrics()`.
- Bumped `BINDING_VERSION` to `3`. Rebuild native addon and JS wrappers together.

### Part 1 — Native TLS & HTTP/2

- Added optional native TLS with rustls, PEM files or in-memory credentials, and ALPN for HTTP/1.1 and HTTP/2. See [configuration](docs/configuration.md).
- Added opt-in HTTP/2 and prior-knowledge h2c with per-connection stream limits, shared request permits, body limits and timeouts.
- Added a separate `shutdownTimeout` for HTTP/1.1 keep-alive shutdown and HTTP/2 GOAWAY, including forced cleanup of stalled requests.
- Updated the native binding version to prevent an older addon from silently ignoring TLS. Rebuild the addon and wrapper together.

## [0.1.0-rc.2](https://github.com/iarley0/NestJX/compare/v0.1.0-rc.1...v0.1.0-rc.2) (2026-12-19)


### Features

* **release:** automate package version bumps ([#3](https://github.com/iarley0/NestJX/issues/3)) ([57a5879](https://github.com/iarley0/NestJX/commit/57a5879659a3d42a9ad40a625cba78371621f3f4))

## v0.1.0-rc.1 (unpublished)

### Verified locally on Linux x64 GNU

- REST CRUD with DTO validation, route and query parameters, a global prefix, response headers, 204 deletes and Nest exceptions.
- Public and protected routes with signed bearer tokens, a Nest guard, role metadata and concurrent request contexts. PostgreSQL 17.12 HTTP tests exercised inserts, reads and cleanup through `pg`.
- Constructor validation for all four [adapter limits](docs/configuration.md). HTTP tests cover overload, timeouts and body limits.
- Release-mode NAPI-RS packaging and a clean [external install](docs/migration.md) of the three local tarballs. Node 24.22.2 and Bun 1.4.5 served GET and JSON POST and shut down. Missing and incompatible bindings failed with platform-specific instructions.

### Phase 7 benchmark highlights

[Four paired rounds](benchmarks/results/alternating-phase7.json) alternated baseline and optimized release builds. At 64 connections, median expected-status responses per second rose from 44,811 to 50,950 for GET /json (+13.7%), 37,685 to 42,346 for POST /echo (+12.4%) and 30,117 to 34,986 for GET /exception (+16.2%, expected HTTP 400). The 24 samples had zero errors and timeouts.

The [recorded environment](benchmarks/results/optimized-phase7.json) was Linux x64 7.3.6-17-omarchy, AMD Ryzen 7 5700G, 16 logical CPUs, Node 24.22.2, Bun 1.4.5, NestJS 12.7.2 and Rust 1.100.1. The [methodology](docs/benchmarks.md) used oha 1.17.0, four workers, 3 s warm-up, 10 s measured windows, 2 s client timeout, HTTP/1.1 keep-alive and 256 request permits (default 128). Closed-loop traffic shared the host with the server and excluded TLS and databases. These historical results do not establish RC production capacity. See [analysis](docs/performance.md).

### Limitations and release checks

HTTP/1.1 only, with buffered requests and responses. Terminate TLS upstream. Streaming, WebSockets, Unix sockets and APIs requiring a Node `net.Server` are [unsupported](docs/compatibility.md).

The local suite also passed on Linux x64 musl in Alpine, including PostgreSQL. Docker consumer tests passed on Linux x64 and emulated ARM64 with both glibc and musl, using Node 22.24.0, 24.24.0, 26.15.1 and Bun 1.4.5. Native ARM64, macOS ARM64 and x64, and Windows x64 runs remain pending.

The local dry run checked all nine archives, including cross-linked binaries for packaging inspection. The release workflow now checks exact file lists, READMEs, licenses, platform metadata and dependency versions. Registry installation remains unverified.
