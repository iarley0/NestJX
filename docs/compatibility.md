# NestJS compatibility

The matrix covers NestJS 12.7.2 and Node.js 24 on Linux x64. A passing row applies only to the behavior described. Run `bun run build` followed by `bun run test` from the workspace root.

**Supported and tested** requires an automated assertion. **Partially supported** identifies a tested subset with known gaps. **Experimental** means verification is incomplete. **Planned** identifies roadmap work with no delivery date. **Unsupported** means the feature is unavailable in this version.

| Feature | Status | Scope and evidence |
| --- | --- | --- |
| Controllers, modules, dependency injection | Supported and tested | [E2E] uses the compiled hello-world module and injected service. |
| HTTP verbs and routing | Supported and tested | [E2E] covers GET, POST, PATCH, PUT, DELETE, OPTIONS, explicit and implicit HEAD, named parameters, redirects and 404s. |
| Guards, ExecutionContext and Reflector | Supported and tested | [Lifecycle] checks HTTP context type, controller, handler metadata, headers and 403. [E2E] checks denied implicit HEAD. |
| Pipes | Supported and tested | [Lifecycle] checks numeric conversion and invalid integer rejection with ParseIntPipe. |
| ValidationPipe | Supported and tested | [Lifecycle] uses class-transformer and class-validator with explicit DTO type, conversion, minimum values and rejection of extra fields. The [benchmark preflight] checks emitted DTO metadata. |
| Interceptors and RxJS | Supported and tested | [Lifecycle] maps a finite Observable into a JSON envelope. |
| Exception filters | Supported and tested | [Lifecycle] filters 400 and 403 responses. [Stress] checks the default async 500 body. |
| Middleware | Partially supported | [Lifecycle] covers global and path-mounted functions, async rejection, short circuits, repeated next calls and a method-specific Nest MiddlewareConsumer. One handler per use call. No Express error middleware, URL rewriting or socket events. |
| Request-scoped providers | Supported and tested | [Lifecycle] checks distinct provider instances and injected REQUEST across 24 concurrent reads. |
| AsyncLocalStorage | Supported and tested | [Lifecycle] checks per-request values across async middleware and controller awaits. |
| CORS | Partially supported | [Lifecycle] checks static origin lists, credentialed preflight, requested headers and denied origins. Dynamic delegates and origin callbacks are rejected. Native errors can precede CORS. |
| Cookies | Supported and tested | [Lifecycle] reads encoded and signed cookies, rejects tampering, sets and clears cookies. [E2E] checks separate Set-Cookie headers. |
| Global prefix | Supported and tested | [Lifecycle] and [E2E] check registered paths and misses outside the prefix. |
| API versioning | Partially supported | [Lifecycle] checks URI version selection and 404 for wrong or missing versions. Header, media-type and custom filters are unsupported. |
| Shutdown hooks | Supported and tested | [Lifecycle] checks module destroy, before-shutdown and application shutdown order on app.close(). [E2E] checks in-flight draining and listener closure. OS signals were not exercised. |
| Backpressure and deadlines | Supported and tested | [Stress] checks 413, 431, 503 and 504, disconnect recovery and single replies. [Native] checks stalled JS and late completion. |
| Other Nest integration packages | Experimental | Test each dependency against the limited server and request objects. No general compatibility claim for third-party plugins. |
| Native TLS | Supported and tested | [Transport] exercises trusted self-signed certificates with PEM files, strings and Buffers, HTTPS, and startup failures. Use adapter `tls` options. |
| HTTP/2 | Supported and tested | [Transport] covers ALPN, prior-knowledge h2c, authority, guards, validation, exceptions, cookies and GOAWAY. [Rust HTTP] checks multiplexing, stream limits, shared permits, deadlines and forced shutdown. No Upgrade or server push. |
| Streaming responses (`StreamableFile`) | Supported and tested | [Streaming] verifies multi-MB file streaming, SHA-256 integrity, `Content-Type`, `Content-Disposition`, `Content-Length`, `ETag`, `HEAD`, error handling and slow-client backpressure over HTTP/1.1 and HTTP/2. |
| Server-Sent Events (`@Sse()`) | Supported and tested | [Streaming] verifies `Observable<MessageEvent>`, `text/event-stream`, `Cache-Control: no-cache`, standard framing (`id`, `event`, `data`, `retry`), HTTP/1.1 and HTTP/2 `RST_STREAM` RxJS teardown (`finalize`), and clean shutdown. |
| Observability (`x-request-id`, `tracing`, metrics) | Supported and tested | [Streaming] and [Rust HTTP] / [Rust Tracing] verify configurable `x-request-id` propagation, structured `tracing` events, atomic runtime metrics and Prometheus text `/metrics` exposition. |
| Request body streaming | Planned | Incoming request bodies remain buffered up to `maxBodySize`. |
| Node server and socket APIs, WebSockets, static files, views, wildcard controller paths | Unsupported | [Adapter] checks representative failures. There is no Node listener or peer IP. |

## Authorization regression test

The [lifecycle test][Lifecycle] sends valid and invalid JSON to the same guarded, prefixed and versioned POST route. A missing or incorrect role returns 403. An authorized request with invalid data or a bad path parameter returns 400. The controller counter remains zero through all denials. A valid request then increments it once and returns a transformed DTO through an interceptor. Invalid JSON syntax can fail in the parser before the guard. Neither failure path should execute the controller.

[Lifecycle]: ../tests/compatibility/lifecycle.test.ts
[E2E]: ../tests/e2e/nest.test.ts
[Transport]: ../tests/e2e/transport.test.ts
[Streaming]: ../tests/e2e/streaming-observability.test.ts
[Rust HTTP]: ../crates/nestjx-http/tests/server.rs
[Rust Tracing]: ../crates/nestjx-http/tests/tracing.rs
[Stress]: ../tests/stress/http.test.ts
[Native]: ../packages/native/test/http.test.ts
[Adapter]: ../packages/platform-rust/test/adapter.test.ts
[benchmark preflight]: ../benchmarks/scripts/run.mts
