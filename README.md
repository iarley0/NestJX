# NestJX

NestJX is an independent, community-built HTTP platform for NestJS. It has no official affiliation with NestJS. Rust handles HTTP/1.1 and HTTP/2 (TLS via rustls/ALPN or h2c), graceful GOAWAY shutdown, bounded response streaming, request IDs, tracing, Prometheus metrics, optional native compression, bounded multipart uploads and routing/resource limits. Node.js runs the official NestJS application through `nestjx`. There is no Express or Fastify fallback.

The stable release has not been published. The native addon and packed consumer install have been verified locally on Linux x64 with glibc and musl. See [compatibility](docs/compatibility.md).

## Run an example

Use stable Rust with Cargo, Clang on Linux, Node.js 24 and Bun 1.4.5. Bun manages workspace dependencies and scripts. Node.js runs the examples.

```sh
bun install --frozen-lockfile
bun run build
bun run --cwd examples/hello-world start
```

Try `GET http://127.0.0.1:3000/hello/Ana?lang=pt` or POST `{"name":"Ana"}` to `/hello`. The examples have no Express or Fastify dependencies.

| Example | Start command | Routes |
| --- | --- | --- |
| [REST](examples/rest-api) | `bun run --cwd examples/rest-api start` | Port 3001. POST `{"name":"apple"}` to `/api/items`, filter with `?search=app`, then GET, PUT or DELETE `/api/items/:id`. |
| [Authentication](examples/authentication) | `bun run --cwd examples/authentication start` | Port 3002. Public `/health`, signed bearer token for `/profile`, admin role for `/admin`. |
| [PostgreSQL](examples/postgres-api/README.md) | `bun run --cwd examples/postgres-api start` | Port 3003. Follow the Compose guide for live inserts and reads. |

The auth demo uses a random signing key per process unless you supply `AUTH_SECRET`. To try the protected routes, start the app with a shared key, then use a second shell with the same key to generate a one-minute token.

```sh
token=$(node --input-type=module -e "import { signToken } from './examples/authentication/dist/app.module.js'; console.log(signToken('ana', ['admin']))")
curl -H "Authorization: Bearer $token" http://127.0.0.1:3002/admin
```

## Configure the adapter

```ts
import 'reflect-metadata'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from 'nestjx'
import { AppModule } from './app.module.js'

const app = await NestFactory.create(AppModule, new RustAdapter({
  maxConnections: 1024,
  maxConcurrentRequests: 128,
  maxBodySize: 1048576,
  requestTimeout: 30000,
  shutdownTimeout: 30000,
}))
app.enableShutdownHooks()
await app.listen(3000, '127.0.0.1')
```

The default listener serves HTTP/1.1. For HTTPS with HTTP/2 negotiation, pass these options to `RustAdapter`.

```ts
new RustAdapter({
  tls: { cert: { path: 'fullchain.pem' }, key: { path: 'key.pem' } },
  http2: { maxConcurrentStreams: 100 },
})
```

Both credentials also accept in-memory PEM strings or Buffers. Setting `http2: true` without TLS enables prior-knowledge h2c alongside HTTP/1.1. `RustAdapter` also supports bounded `StreamableFile` and `@Sse()` streaming (`streamChannelCapacity`), configurable `x-request-id` propagation (`requestId`), structured Rust `tracing`, and runtime/Prometheus metrics via `adapter.getMetrics()` and `adapter.getPrometheusMetrics()`. During `app.close()`, Rust stops accepting connections, gracefully closes active SSE streams, and drains requests and streams up to `shutdownTimeout` milliseconds.

Buffered response compression is opt-in with `compression: true` or explicit encoding/threshold/level options. gzip, Brotli and Zstandard are negotiated natively; streaming responses are deliberately not compressed. Bounded multipart parsing is opt-in with the four `multipart` limits and the outer `maxBodySize` cap; parsed files are available on `RustRequest.file` / `.files`. See [configuration](docs/configuration.md).

`@nestjs/swagger` works with `SwaggerModule.createDocument()` and `SwaggerModule.setup('docs', ...)`; the adapter serves the generated OpenAPI JSON and Swagger UI assets without Express/Fastify. Install `@nestjs/swagger` in the consuming Nest app. Express Multer interceptors and custom Swagger middleware/server hooks remain unsupported.

At 1,024 open TCP connections, `maxConnections` pauses new accepts. Idle keep-alive sockets count toward that limit. The independent `maxConcurrentRequests` default is **128**. A 129th simultaneous request receives **HTTP 503** if all request permits are occupied, even with spare sockets. Slow body reads and unsettled JS work both consume capacity. Raising only the connection limit cannot prevent these 503s.

Tune connections for proxy and client reuse. Load test higher request limits only with CPU, memory and database pool headroom. Watch tail latency, 503s, `adapter.getMetrics()` and `/metrics` via `adapter.getPrometheusMetrics()`. See [configuration](docs/configuration.md) for ranges, streaming backpressure, observability options and the bounded Node-API queue.

## Release verification

| Status | Native targets |
| --- | --- |
| Full local suite, including PostgreSQL | `linux-x64-gnu` on Node 24.22.2; `linux-x64-musl` on Alpine with Node 24.24.0 |
| Packed consumer in Docker, including QEMU emulation | `linux-x64-gnu`, `linux-x64-musl`, `linux-arm64-gnu`, `linux-arm64-musl` on Node 22.24.0, 24.24.0, 26.15.1 and Bun 1.4.5 |
| Hosted Actions release build and tarball audit | All seven native targets passed across Node 22, 24 and 26 for the published prerelease; stable `v0.5.0` verification is pending |
| Stable release native-runner verification still pending | Must pass the `v0.5.0` release workflow on `darwin-arm64`, `darwin-x64`, and `win32-x64-msvc` |

[CI](.github/workflows/ci.yml) targets Node 22, 24 and 26 across all seven platforms. A missing or incompatible binding fails at import with OS, architecture, Linux libc and recovery instructions. Keep optional dependencies enabled.

Conventional commits on `main` create or update a version [release pull request](docs/releasing.md). It keeps the public package and native package versions synchronized. After merging it, run the manual [Release npm packages workflow](.github/workflows/release.yml): it defaults to verification only, and publishing requires an explicit publish run plus approval from the `npm-release` environment.

## Check and benchmark

Run `bun run ci:local` from the workspace root. It runs [the CI script](scripts/ci.sh), including a frozen Bun install, Rust checks, debug and release builds, typechecking, lint, HTTP tests and an external consumer install. With Docker Compose it starts PostgreSQL on a temporary loopback port and removes the container on exit. Set `POSTGRES_URL` to use an existing **test** database with the [example schema](examples/postgres-api/init.sql). Without either, the live database test is skipped.

The [consumer check](docs/migration.md) requires Bash, tar and npm for packing. To retest the same archives after switching Node versions, run `bun run test:consumer --packed tarballs`. To audit a complete set of seven binaries and two wrappers, run `node scripts/verify-tarballs.cjs tarballs`. Neither command publishes packages.

The manual [benchmark workflow](.github/workflows/benchmarks.yml) runs the full oha suite.

The Phase 7 Linux x64 GNU environment used Node 24.22.2, Bun 1.4.5, NestJS 12.7.2, Rust 1.100.1, and an AMD Ryzen 7 5700G. Four paired rounds alternating baseline and optimized release builds at 64 connections with 256 permits measured median throughput changes of **+13.7% GET JSON**, **+12.4% POST JSON**, and **+16.2% exception responses**. The runner used oha 1.17.0, three-second warm-up and ten-second measured windows, four workers and HTTP/1.1 loopback keep-alive. These short, closed-loop same-host runs exclude TLS and database access. Results apply only to that workload. See [benchmark methodology and caveats](docs/benchmarks.md) and [raw analysis](docs/performance.md).

- [Architecture](docs/architecture.md) and [threading model](docs/threading-model.md)
- [Migration guide](docs/migration.md) and [adapter API](packages/platform-rust/README.md)
- [Security](SECURITY.md) and [changelog](CHANGELOG.md)

[MIT license](LICENSE)
