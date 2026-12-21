# nestjx

Run a NestJS 12 application on the NestJX Rust HTTP/1.1 server. From the workspace
root, use Node.js 24 and the pinned Bun workspace tools.

```sh
bun install --frozen-lockfile
bun run build
bun run test:e2e
bun run --cwd examples/hello-world start
```

The build compiles the native addon for the current platform and emits TypeScript
declarations. Rebuild after changing the Rust bridge or switching platforms.
A missing or incompatible addon fails at import.

```ts
import 'reflect-metadata'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from 'nestjx'
import { AppModule } from './app.module.js'

const app = await NestFactory.create(AppModule, new RustAdapter({
  maxConnections: 10000,
  requestTimeout: 30000,
  maxBodySize: 1048576,
}))
await app.listen(3000)
```

Try `GET /hello/Ana?lang=pt` or `POST /hello` with JSON `{"name":"Ana"}`.
The default listener is 127.0.0.1. Supply an IP literal as the second argument
to `listen`. Port 0 selects an ephemeral port available via `await app.getUrl()`.
Use `await app.close()` to stop accepting connections and drain active requests.

## Request lifecycle

Nest registers its handler proxies with the adapter. Global prefixes are part of
the registered paths. Rust matches the method and path, enforces limits and
dispatches the selected proxy on Node. Missing routes reach Nest's not-found
handler. Parser errors reach its exception layer. Native limit failures
(413, 503, 504) precede or interrupt JS dispatch and use native responses.
See [request ownership and shutdown](../../docs/threading-model.md) for the
defaults, cancellation behavior and shutdown deadline. The adapter maps
`requestTimeout` to milliseconds and `maxBodySize` to bytes.

- GET, POST, PUT, PATCH, DELETE, OPTIONS and HEAD use case-sensitive static
  paths and whole `:name` segments. Trailing slashes are significant. HEAD uses
  GET when no matching HEAD route is registered. Hyper omits the response body.
- `RustRequest` exposes decoded parameters, flat query values (arrays for
  repeated keys), lower-case headers and a parsed body. JSON and text use UTF-8.
  Other binary data stays in a Buffer. Nest's `rawBody` option preserves the
  original bytes. Node's querystring parser limits query and form fields to 1,000.
- Return an object for JSON, a string for text, or a Buffer for binary data.
  Nest sets the status and headers and handles redirects. For manual replies,
  use `@Res() res: RustResponse` with `status`, `setHeader`, `appendHeader`,
  `send` or `end`. Append cookies individually. Hyper owns HTTP framing.

## Middleware and limits

Register one function per `app.use()` call or use Nest's middleware consumer.
Static `app.enableCors()` options and URI versioning work within the
[tested scope](../../docs/compatibility.md). Set `maxConcurrentRequests` on
the adapter to bound HTTP and unsettled JavaScript work (default 128).
The HTTP request head is limited to 16 KiB.

`app.getHttpServer()` exposes `address()`, `once('error', ...)` and
`removeListener('error', ...)` for Nest startup. Other Node server operations
throw. Shared sockets, WebSockets, Unix sockets, `forceCloseConnections` and `return503OnClosing` are unsupported. The native request has no socket or peer IP for `@Ip()`.

These adapter methods throw when used.

- `setOnRequestHook` and `setOnResponseHook`.
- `setViewEngine` and `render`. `useStaticAssets` serves enumerated files from an explicit directory and prefix (used by Swagger); general-purpose dynamic static hosting is not provided.
- `applyVersionFilter` for header, media-type or custom version selection.

Use static or named parameter paths without wildcards, optional groups or
regular expressions. Ordinary responses use the buffered fast path, while
`StreamableFile` and `@Sse()` stream over a bounded native channel with
backpressure and disconnect cancellation. Call `adapter.getMetrics()` and
`adapter.getPrometheusMetrics()` for runtime observability.

See the repository [configuration guide](../../docs/configuration.md) for all limits, the default 128 concurrent-request permits, and the conditions that produce HTTP 503 overload responses.

## Native edge policies

Enable any combination of the three layers. They run in Rust after HTTP validation
and body limits, in the order rate limit, JWT, then cache. Rejections and hits skip
all JavaScript middleware, guards and controllers. Misses use the normal Nest lifecycle.

```ts
import { Controller, Get } from '@nestjs/common'
import { Edge, RustAdapter } from 'nestjx'

const adapter = new RustAdapter({
  edge: {
    jwt: { algorithm: 'HS256', key: process.env.AUTH_SECRET!, issuer: 'example', audience: 'api' },
    rateLimit: { capacity: 100, refillPerSecond: 20 },
    cache: { maxBytes: 8 * 1024 * 1024 },
  },
})

@Controller()
class StatusController {
  @Get('health')
  @Edge({ auth: false, cacheTtlMs: 1000, rateLimit: { capacity: 10, refillPerSecond: 5 } })
  health() { return { status: 'ok' } }
}
```

- JWT protects requests by default when configured. Use a random secret of at least
  32 bytes for HS256 or a PEM public key for RS256 or EdDSA. Tokens require a valid
  signature, expiration, issuer and audience. Rust checks `nbf` when present. The
  adapter exposes verified claims as `RustRequest.authClaims`. Rust strips incoming
  `x-nestjx-auth-claims` even if JWT is disabled. Keep authorization checks in guards.
- Rate limits use a process-local token bucket shared across clients. A method
  override replaces the global bucket for that method and route pattern. Path
  parameter values share one bucket. Responses include `x-ratelimit-remaining`,
  and 429 includes `Retry-After`.
- Set `cacheTtlMs` **only for public responses that are identical across users**.
  Do not cache routes that rely on a guard, personalized headers or middleware side
  effects. The cache stores buffered 200 responses by method (GET or HEAD), host,
  path, query and Accept-Encoding. Authorization, cookies, Set-Cookie, cache-control
  directives and unsupported Vary values bypass caching. Entries expire on read
  and are evicted in insertion order. The byte budget covers keys, headers,
  bodies and entry sizes, excluding allocator and map overhead. Eligible responses
  include `x-nestjx-cache: HIT` or `MISS`.
- Read per-layer short circuits through `adapter.getMetrics().edgeShortCircuits`
  or `nestjx_edge_short_circuit_total` in `adapter.getPrometheusMetrics()`.
  Rebuild the matching native addon when upgrading. Older binaries cannot enforce
  these policies and are rejected at load time.
