# Configuration and overload

Pass limits to the adapter when creating the app. These are the defaults per listener.

```ts
const adapter = new RustAdapter({
  maxConnections: 1024,
  maxConcurrentRequests: 128,
  requestTimeout: 30_000,
  shutdownTimeout: 30_000,
  http2: false,
  maxBodySize: 1_048_576,
  streamChannelCapacity: 16,
  requestId: { header: 'x-request-id', trustIncoming: true, echo: true },
  metrics: { latencyBuckets: true },
  compression: {
    encodings: ['br', 'gzip', 'zstd'],
    threshold: 1024,
    level: 5,
  },
  multipart: {
    maxFileSize: 1_048_576,
    maxFiles: 4,
    maxFields: 16,
    maxFieldSize: 16_384,
  },
})
```

| Option | Unit | Minimum | What the limit controls |
| --- | --- | ---: | --- |
| `maxConnections` | TCP connections | 1 | Accepted sockets, including idle keep-alive connections |
| `maxConcurrentRequests` | requests | 1 | Active HTTP work (including active streams) and outstanding JavaScript callbacks |
| `requestTimeout` | milliseconds | 1 | Separate deadlines for the TLS handshake, HTTP/1 headers or first HTTP/2 request, and each request's body plus dispatch up to response head commitment. |
| `shutdownTimeout` | milliseconds | 1 | Total time to drain accepted connections and streams before forced closure. |
| `maxBodySize` | bytes | 0 | Declared and streamed request bodies. Zero accepts only empty bodies. |
| `streamChannelCapacity` | chunks | 1 | Bounded per-stream async channel capacity between Node.js and Hyper (default `16`). |

`compression` is disabled by default. Set it to `true` or to `{ encodings, threshold, level }`. Encodings default to gzip, Brotli (`br`) and Zstandard (`zstd`); threshold defaults to 1,024 bytes and level to 5 (0–11). Negotiation honors `q` weights and `identity`. Buffered responses below threshold, SSE, already encoded responses, and image/video/audio/archive media types are not compressed. The native Rust layer sets `Vary: Accept-Encoding` and recalculates `Content-Length`; streamed responses are not compressed. All three encoders use pure-Rust implementations and do not require system compression libraries.

`multipart` opts into parsing multipart requests into `req.body`, `req.file` and `req.files`. All four integer limits are required and nonnegative. `maxBodySize` remains the outer hard request limit; file and field limits are enforced before copying values into JavaScript Buffers/strings. Exceeding a size/count limit returns 413 and malformed framing returns 400. Parsing operates on the already bounded request buffer and is not streaming. The Express Multer interceptors from `@nestjs/platform-express` need a Node request stream and are not supported; handlers can consume the parsed Rust request directly.

All six numeric options require integers up to 4,294,967,295. Omit unused keys. Explicit `undefined`, `null`, numeric strings, fractions, `NaN`, infinity and values outside the range raise a `RangeError` naming the option. Unknown names and invalid options containers raise a `TypeError`. The constructor takes a snapshot, so subsequent changes to the input object have no effect. Convert environment strings explicitly before passing them in.

## TLS and HTTP/2

The default listener serves cleartext HTTP/1.1. Enable HTTPS and HTTP/2 together on one port with the following adapter options.

```ts
const adapter = new RustAdapter({
  tls: {
    cert: { path: '/run/secrets/fullchain.pem' },
    key: { path: '/run/secrets/key.pem' },
  },
  http2: { maxConcurrentStreams: 64 },
  shutdownTimeout: 10_000,
})
```

Each of `tls.cert` and `tls.key` accepts a PEM string, a Buffer containing PEM, or `{ path: string }`. Supply the leaf certificate first, then intermediates, and a matching unencrypted private key. Relative paths resolve from the process working directory. File reads and rustls validation happen before binding. An unreadable file, malformed PEM or key mismatch rejects `app.listen()`. Restart the listener to pick up new files. Configure TLS on the adapter. Nest's Node-specific `httpsOptions` is unsupported.

| `tls` | `http2` | Protocols |
| --- | --- | --- |
| omitted | omitted or false | HTTP/1.1 |
| configured | omitted or false | HTTPS with HTTP/1.1 only |
| configured | true or object | ALPN prefers `h2`, also offers `http/1.1`. Without ALPN the server uses HTTP/1.1. |
| omitted | true or object | HTTP/1.1 and cleartext HTTP/2 by prior knowledge (h2c). HTTP/1.1 Upgrade is unsupported. |

`http2: true` advertises 100 concurrent streams per connection. Set `http2.maxConcurrentStreams` to an integer from 1 to 4,294,967,295 to override it. All connections share the same request and callback limits. A stream that exceeds a body limit or request deadline gets its own 413 or 504 response. Other streams can continue.

`app.close()` stops accepts, disables HTTP/1 keep-alive and sends HTTP/2 GOAWAY. The shutdown deadline covers all remaining work together. On expiry the server drops unfinished connections and replies. Already running JavaScript can still perform side effects. Give the process enough time for Nest hooks and the drain before terminating it.

The lower-level `@nestjx/native` API uses the same `tls` and `http2` shapes, with `requestTimeoutMs`, `shutdownTimeoutMs` and `maxBodyBytes` for the corresponding adapter limits.

## Why a server with free connections can return 503

At 1,024 connections the listener pauses accepting sockets until one closes. Clients may wait in the OS backlog or time out. Idle keep-alive sockets use connection slots without holding request permits.

With 200 open connections and 128 requests still reading bodies or awaiting responses, a 129th simultaneous request gets HTTP 503 before Nest runs. Increasing `maxConnections` alone leaves that threshold unchanged. Two separate permit pools use the same `maxConcurrentRequests` setting.

- Rust acquires an HTTP permit before reading the body. It releases the permit when dispatch ends, times out or is cancelled.
- Before entering Node-API, Rust reserves capacity for JS work. A running callback can hold this permit after a disconnect or timeout until the handler settles. Exhausting either pool returns 503.
- The Node-API queue has 128 slots. With more than 128 permits, admitted requests can wait asynchronously for a slot within their deadline. A full queue reported by Node-API can still produce 503.

A body over the limit produces 413, an oversized request head can produce 431, and exceeding the body and dispatch deadline produces 504. These native errors and 503 responses bypass Nest exception filters. A timed-out write can still finish in JavaScript. Retry only operations safe to repeat.

## Response streaming and backpressure

`RustAdapter` preserves the single-buffer fast path for ordinary JSON, text and binary responses, while supporting bounded response streaming for NestJS `StreamableFile` and `@Sse()` endpoints over HTTP/1.1, HTTPS and HTTP/2.

- **Backpressure (`streamChannelCapacity`)**: JS writes synchronously into a bounded Tokio channel (`16` chunks by default). When a slow client fills the channel, JS pauses upstream Node `Readable` / `SseStream` producers and awaits channel readiness without buffering unbounded chunks in Rust or Node.js.
- **Disconnect cancellation**: Closing an HTTP/1.1 socket or resetting an HTTP/2 stream (`RST_STREAM`) drops the Hyper stream body immediately, signalling Node.js to destroy open `StreamableFile` descriptors or unsubscribe `@Sse()` RxJS Observables (`finalize` / `@SseSignal()`).
- **Graceful shutdown**: `app.close()` gracefully closes active `@Sse()` streams (invoking RxJS teardown and flushing clean EOF) and drains in-flight requests and `StreamableFile` transfers up to `shutdownTimeout`, force-aborting any remaining stalled streams when the deadline elapses.

## Observability (`x-request-id`, `tracing`, Prometheus)

- **`requestId`** (`boolean | { header?: string; trustIncoming?: boolean; echo?: boolean }`, default enabled): Accepts single safe incoming header values (1–128 ASCII `[A-Za-z0-9._:/-]`) when `trustIncoming` is true, or generates a monotonic ID in Rust otherwise. Exposes the resolved ID on `req.id` and echoes it on response headers when `echo` is true. Set `requestId: false` to disable incoming propagation and response header echo while retaining internal IDs on `req.id`.
- **Rust `tracing`**: Connection accept, TLS/ALPN negotiation, request dispatch, 503 overload, 504 timeouts, stream start/complete/cancel and graceful shutdown are instrumented via `tracing`. When no subscriber is installed, checks short-circuit at negligible cost.
- **`metrics`** (`boolean | { latencyBuckets?: boolean }`, default `{ latencyBuckets: true }`): `adapter.getMetrics()` (and `adapter.metrics()`) returns atomic gauges, counters (`activeConnections`, `activeRequests`, `activeStreams`, `totalRequests`, `totalResponses2xx/3xx/4xx/5xx`, `totalErrors`, `totalTimeouts`, `totalRejectedOverload`, `totalStreamDisconnects`) and cumulative request latency buckets. `adapter.getPrometheusMetrics({ prefix? })` formats them as standard Prometheus text exposition (`0.0.4`) ready to serve from a `/metrics` route.

## Tuning in production

Size connections for keep-alive reuse, proxy connection pools and file descriptor budgets. Load test with representative bodies and downstream latency. Compare `adapter.getMetrics()` fields `activeConnections`, `activeRequests`, `activeStreams`, `callbacks` and `totalTimeouts` with HTTP status counts, p95/p99 latency, CPU, memory and database pool wait time. The `rejected` counter includes other native errors besides `totalRejectedOverload` (503).

If requests reach 128 while CPU, memory and downstream services have headroom, try 192 or 256 permits and repeat the test. If latency or pool waits grow, reduce admission or scale out. Incoming request bodies are still buffered up to `maxBodySize`. Budget for concurrent request bodies and streaming channel chunks, and set proxy timeouts to allow for the server deadline.

## Native binary loading

The loader uses the local `nestjx.<target>.node` when present. Otherwise it loads the matching optional package, for example `@nestjx/native-linux-x64-gnu`. A missing, unloadable or incompatible binding fails at import with the OS, architecture, matching package and rebuild instructions. On Linux the runtime report identifies glibc as `gnu` and its absence as `musl`. There is no Express or Fastify fallback.

Install with optional dependencies enabled on the deployment platform. Avoid copying `node_modules` between libc variants or architectures. Keep the binary package version aligned with `@nestjx/native`. For a source checkout run `bun install --frozen-lockfile` and `bun run build`. See [local and pending targets](../README.md) and [request ownership](threading-model.md).
