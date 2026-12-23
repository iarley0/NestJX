# NestJX

NestJX is an independent, community-built HTTP platform for NestJS (no official affiliation with NestJS) with two modes over the same Rust HTTP/Edge engine and no Express or Fastify fallback: **Offload mode** (`nestjx` / `RustAdapter`) accelerates an existing TypeScript NestJS application with TLS, HTTP/2, native `gzip`/`br`/`zstd` compression, JWT verification, token-bucket rate limiting, and response caching in Rust before V8, while **Native mode** (`nestjx-native` + `nestjx-cli`) runs a 100% Rust backend with NestJS-style DX (`#[module]`, `#[controller]`, dependency injection, and OpenAPI `/docs`) as a single binary. The release binary for `examples/native-rest-api` on Linux x64 measures **7,822,032 bytes (7.46 MiB)** at `target/release/native-rest-api`.

### Offload mode (`nestjx` / `RustAdapter`)

```ts
import 'reflect-metadata'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from 'nestjx'
import { AppModule } from './app.module.js'

const app = await NestFactory.create(AppModule, new RustAdapter({
  compression: true,
  edge: {
    jwt: { algorithm: 'HS256', key: process.env.AUTH_SECRET!, issuer: 'example', audience: 'api' },
    rateLimit: { capacity: 100, refillPerSecond: 20 },
    cache: { maxBytes: 8 * 1024 * 1024 },
  },
}))
app.enableShutdownHooks()
await app.listen(3000, '127.0.0.1')
```

### Native mode (`nestjx-native` + `nestjx-cli`)

```rust
use nestjx_native::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, OpenApiSchema)]
pub struct GreetingResponse {
    pub app: String,
    pub message: String,
}

#[injectable]
#[derive(Debug)]
pub struct AppService;

impl AppService {
    pub fn greeting(&self) -> GreetingResponse {
        GreetingResponse {
            app: "hello".to_owned(),
            message: "Hello from NestJX native Rust!".to_owned(),
        }
    }
}

#[injectable]
#[derive(Debug)]
pub struct AppController {
    service: Arc<AppService>,
}

#[controller]
impl AppController {
    #[get("/")]
    #[openapi(response = GreetingResponse)]
    pub fn index(&self) -> Json<GreetingResponse> {
        Json(self.service.greeting())
    }
}

#[module(providers = [AppService], controllers = [AppController])]
#[derive(Debug)]
pub struct AppModule;
```

```sh
nestjx new my-app   # scaffold a standalone pure-Rust NestJX app
nestjx dev          # rebuild and restart on .rs / Cargo.toml changes
nestjx build        # compile an optimized release binary and print its path and size
```

`nestjx new` scaffolds a standalone Rust project, `nestjx dev` watches `.rs` and `Cargo.toml` files and restarts the debug binary, and `nestjx build` compiles a release binary and reports its exact path and size. The `examples/native-rest-api` release binary on Linux x64 is **7,822,032 bytes (7.46 MiB)** at `target/release/native-rest-api`.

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

The manual [benchmark workflow](.github/workflows/benchmarks.yml) runs the closed-loop oha suite. For open-loop, cgroup-constrained SLO comparisons across all four NestJS adapters, run the cost-efficiency harness on Linux with Docker and `oha`:

```sh
bun run benchmark:cost-efficiency -- \
  --profiles 2 --scenarios edge-offload --compression-levels 5 \
  --rates 400 800 1200 1600 2000 2400 2800

bun run benchmark:cost-efficiency -- \
  --profiles 2 --scenarios json \
  --rates 4000 8000 12000 16000 20000 24000
```

Both runs below used Linux x64 (AMD Ryzen 7 5700G, 16 logical CPUs), Docker `node:24-bookworm-slim` (Node v24.24.0 inside the app container), NestJS 12.7.2, Rust 1.100.1, `oha 1.17.0` on the host, a `1 vCPU / 256 MiB` cgroup v2 container limit (profile 2), 5 s warm-up, 30 s measured windows, 3 repetitions per rate, and SLO thresholds of `p95 <= 50 ms`, `p99 <= 100 ms`, **zero unexpected errors, zero timeouts**, and zero OOM kills. Every `passedSlo: true` sample in both JSON files recorded 0 errors and 0 timeouts. NestJX used its default `maxConcurrentRequests: 128` admission cap.

### Edge-offload comparison (1 vCPU / 256 MiB)

Raw data: [cost-efficiency-20261221T221132226131Z.json](benchmarks/results/cost-efficiency-20261221T221132226131Z.json). Workload: 25,122-byte JSON catalog compressed with gzip or Brotli (`br`) at level 5 (2,652 B gzip on NestJX, 2,699 B gzip on the other adapters, 1,704 B Brotli on all four), token-bucket rate limiting (`x-ratelimit-remaining`), HS256 JWT verification on 80% of traffic (`/catalog`), and 20% cache hits on public responses (`/public`). Every cell reached uncensored saturation on the 400-RPS step ladder; latency, memory, and CPU values are 3-repetition medians at each adapter's maximum passing rate.

| Adapter | gzip max RPS | gzip p95 / p99 (ms) | gzip peak mem (MiB) | gzip CPU (s/1M) | br max RPS | br p95 / p99 (ms) | br peak mem (MiB) | br CPU (s/1M) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `nestjs-express` | 800 | 0.96 / 1.63 | 82.8 | 871.8 | 400 | 1.01 / 1.39 | 85.0 | 1,085.0 |
| `nestjs-node` | 800 | 0.85 / 1.51 | 76.8 | 825.5 | 400 | 0.95 / 1.38 | 83.3 | 1,034.0 |
| `nestjs-fastify` | 1,600 | 9.83 / 36.41 | 104.8 | 495.1 | 1,200 | 1.13 / 12.93 | 91.9 | 624.4 |
| `nestjx` | 1,600 | 0.84 / 2.69 | 70.4 | 561.3 | 1,200 | 0.89 / 1.27 | 71.9 | 692.4 |

- Versus `nestjs-express` and `nestjs-node`, `nestjx` sustained **2x** the SLO-passing rate on gzip (1,600 vs 800 RPS) and **3x** on Brotli (1,200 vs 400 RPS). At the next ladder step, `nestjs-express` passed 0/3 at 1,200 gzip and 0/3 at 800 br; `nestjs-node` passed 2/3 at 1,200 gzip and 1/3 at 800 br.
- Versus `nestjs-fastify`, both adapters tied on the 400-RPS step ladder at **1,600 RPS (gzip)** and **1,200 RPS (br)** (`nestjx` passed 2/3 at 2,000 gzip and 0/3 at 1,600 br; `nestjs-fastify` passed 0/3 at both). At those ceilings, `nestjx` held lower tail latency (p99 **2.69 ms vs 36.41 ms** on gzip; **1.27 ms vs 12.93 ms** on br), lower event-loop p99 (**20.96 ms vs 38.24 ms** on gzip; **20.87 ms vs 26.59 ms** on br), and lower peak cgroup memory (**70.4 MiB vs 104.8 MiB** on gzip; **71.9 MiB vs 91.9 MiB** on br). At those peak rates, `nestjs-fastify` used less CPU per million requests (**495.1 vs 561.3 s/1M** on gzip; **624.4 vs 692.4 s/1M** on br).

### Trivial `GET /json` caveat (1 vCPU / 256 MiB)

Raw data: [cost-efficiency-20261221T233652544110Z.json](benchmarks/results/cost-efficiency-20261221T233652544110Z.json). On a trivial 19-byte uncompressed `GET /json` route with no JWT, rate limiting, caching, or compression, every request crosses the Rust/Node-API boundary without offloaded edge work to amortize that cost. Under the same `1 vCPU / 256 MiB` limit and zero-error/zero-timeout SLO, `nestjs-node`, `nestjs-fastify`, and `nestjs-express` all sustained higher single-vCPU throughput than `nestjx`:

| Adapter | Max SLO RPS | Next step | At max: p95 / p99 (ms) | At max: peak mem (MiB) | At 8,000 RPS: p95 / p99 (ms) | At 8,000 RPS: CPU (s/1M) |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| `nestjs-express` | 12,000 | 0/3 at 16,000 | 6.36 / 26.10 | 81.2 | 0.86 / 1.18 | 76.6 |
| `nestjs-fastify` | 20,000 | 0/3 at 24,000 | 8.74 / 41.61 | 90.3 | 0.51 / 0.72 | 47.8 |
| `nestjs-node` | 20,000 | 1/3 at 24,000 | 1.52 / 4.79 | 84.1 | 0.45 / 0.62 | 43.6 |
| `nestjx` | 8,000 | 2/3 at 12,000 | 0.35 / 0.54 | 69.2 | 0.35 / 0.54 | 53.3 |

All four adapters saturated uncensored with zero errors and zero timeouts across all 48 passing samples. At 12,000 RPS on `nestjx`, two repetitions passed with 0 errors and 0 timeouts, while one repetition shed 66 of 359,979 requests with HTTP 503 under the default `maxConcurrentRequests: 128` cap, failing the zero-error SLO. These single-profile same-host runs exclude TLS and database I/O and do not imply broad infrastructure savings. See [infrastructure efficiency methodology](docs/infrastructure-efficiency.md), [historical closed-loop benchmarks](docs/benchmarks.md), and [Phase 7 raw analysis](docs/performance.md).

### Phase 6 four-tier comparison (`nestjx-native`, 1 vCPU / 256 MiB)

All four runs below compare `nestjs-express`, `nestjs-fastify`, `nestjx`, and pure-Rust `nestjx-native` under profile 2 (`1 vCPU / 256 MiB` cgroup v2) with 5 s warm-up, 30 s measured windows, 3 repetitions per rate, `p95 <= 50 ms`, `p99 <= 100 ms`, zero unexpected errors, and zero timeouts. Every JSON records `workingTreeDirty: false` and comes from commit `96b221c` or a descendant (Rust gzip via `zlib-rs` with preallocated compression buffers). Values are 3-repetition medians at each adapter's highest all-pass rate.

#### `GET /json` (30 s × 3 reps)

Raw data: [cost-efficiency-20261223T001112286007Z.json](benchmarks/results/cost-efficiency-20261223T001112286007Z.json). 46/51 load samples passed SLO; rate ladder was `[8k, 12k, 16k, 20k, 24k, 32k, 40k, 48k, 60k]`.

| Adapter | Max SLO RPS | Next step | p95 / p99 (ms) | Peak mem (MiB) | CPU (s/1M) |
| --- | ---: | --- | ---: | ---: | ---: |
| `nestjs-express` | 8,000 | 2/3 at 12,000 | 1.00 / 1.41 | 80.9 | 81.9 |
| `nestjs-fastify` | 16,000 | 0/3 at 20,000 | 1.35 / 7.83 | 87.7 | 48.0 |
| `nestjx` | 8,000 | 2/3 at 12,000 | 0.47 / 0.77 | 69.2 | 62.4 |
| `nestjx-native` | 60,000+ | right-censored (ladder cap) | 1.17 / 1.44 | 16.7 | 8.6 |

#### `POST /validate` (30 s × 3 reps)

Raw data: [cost-efficiency-20261223T004527995370Z.json](benchmarks/results/cost-efficiency-20261223T004527995370Z.json). 43/51 load samples passed SLO; ladder: `[2k, 4k, 8k, 12k, 16k, 24k, 32k]`.

| Adapter | Max SLO RPS | Next step | p95 / p99 (ms) | Peak mem (MiB) | CPU (s/1M) |
| --- | ---: | --- | ---: | ---: | ---: |
| `nestjs-express` | 4,000 | 0/3 at 8,000 | 0.75 / 1.01 | 93.1 | 128.7 |
| `nestjs-fastify` | 8,000 | 0/3 at 12,000 | 1.12 / 1.90 | 93.5 | 86.1 |
| `nestjx` | 4,000 | 1/3 at 8,000 | 0.37 / 0.52 | 74.1 | 94.8 |
| `nestjx-native` | 32,000+ | right-censored (ladder cap) | 0.73 / 0.95 | 16.6 | 11.1 |

#### `compression` gzip level 5 (30 s × 3 reps)

Raw data: [cost-efficiency-20261223T012659638574Z.json](benchmarks/results/cost-efficiency-20261223T012659638574Z.json). 63/66 load samples passed SLO; ladder: `[400, 800, 1200, 1600, 2000, 2400, 3200, 4000]`.

| Adapter | Max SLO RPS | Next step | p95 / p99 (ms) | Peak mem (MiB) | CPU (s/1M) |
| --- | ---: | --- | ---: | ---: | ---: |
| `nestjs-express` | 800 | 2/3 at 1,200 | 0.84 / 1.71 | 86.9 | 810.3 |
| `nestjs-fastify` | 2,000 | 2/3 at 2,400 | 10.77 / 40.44 | 115.0 | 415.3 |
| `nestjx` | 1,600 | 2/3 at 2,000 | 0.65 / 1.47 | 74.1 | 475.7 |
| `nestjx-native` | 4,000+ | right-censored (ladder cap) | 0.77 / 0.95 | 61.7 | 105.9 |

#### `edge-offload` gzip + br level 5 (30 s × 3 reps)

Raw data: [cost-efficiency-20261223T195857250308Z.json](benchmarks/results/cost-efficiency-20261223T195857250308Z.json). Workload: 25,122-byte JSON catalog compressed at level 5 (2,699 B gzip on Express/Fastify and 2,930 B gzip on NestJX/native; 1,704 B Brotli on all four), token-bucket rate limiting (`x-ratelimit-remaining`), HS256 JWT verification on 80% of traffic (`/catalog`), and 20% cache hits on public responses (`/public`). 99/120 load samples passed SLO; ladder: `[400, 800, 1200, 1600, 2000, 2400, 3200, 4000]`.

| Adapter | gzip max RPS | gzip p95 / p99 (ms) | gzip peak mem (MiB) | gzip CPU (s/1M) | br max RPS | br p95 / p99 (ms) | br peak mem (MiB) | br CPU (s/1M) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `nestjs-express` | 800 | 0.92 / 1.59 | 79.6 | 853.2 | 800 | 0.99 / 2.03 | 109.8 | 961.7 |
| `nestjs-fastify` | 1,600 | 13.74 / 38.22 | 108.6 | 499.5 | 1,200 | 15.85 / 31.94 | 95.5 | 632.7 |
| `nestjx` | 2,000 | 6.25 / 18.03 | 135.3 | 479.0 | 1,200 | 0.85 / 1.19 | 72.7 | 676.0 |
| `nestjx-native` | 4,000+ | 1.19 / 1.41 | 48.2 | 169.6 | 2,400 | 1.41 / 1.75 | 19.6 | 343.8 |

- `nestjx` reached **2,000 RPS gzip** (2.5x `nestjs-express` at 800 and 1.25x `nestjs-fastify` at 1,600) and **1,200 RPS br** (1.5x `nestjs-express` at 800, tied with `nestjs-fastify` at 1,200).
- `nestjx-native` reached **4,000+ RPS gzip** (right-censored at the ladder cap; 2x `nestjx`, 2.5x `nestjs-fastify`, 5x `nestjs-express`) and **2,400 RPS br** (2x both `nestjx` and `nestjs-fastify`, 3x `nestjs-express`). At those ceilings it used less CPU per million requests than `nestjx` (**169.6 vs 479.0 s/1M** on gzip; **343.8 vs 676.0 s/1M** on br) and lower peak memory (**48.2 vs 135.3 MiB** on gzip; **19.6 vs 72.7 MiB** on br).
- Versus `nestjs-fastify` at their respective ceilings, `nestjx` held lower p99 on both encodings (**18.03 vs 38.22 ms** on gzip; **1.19 vs 31.94 ms** on br) and lower peak memory on br (**72.7 vs 95.5 MiB**); gzip peak memory was higher (**135.3 vs 108.6 MiB**) and CPU was mixed (**479.0 vs 499.5 s/1M** on gzip; **676.0 vs 632.7 s/1M** on br).
- Next-step failure detail: at 1,200 gzip `nestjs-express` failed 0/3 on latency (p95 449.87–995.91 ms) and at 1,200 br failed 0/3 (two connection-refused failures and one container OOM kill). `nestjs-fastify` failed 0/3 at 2,000 gzip and 1,600 br with timeouts; `nestjx` failed 0/3 at 2,400 gzip and 1,600 br with unexpected errors and p95/p99 breaches (no timeouts or OOM); `nestjx-native` failed 0/3 at 3,200 br with 0 errors and 0 timeouts but p95 1,500.56–2,420.90 ms. Every `passedSlo: true` sample recorded 0 errors, 0 timeouts, and no OOM.

- [Architecture](docs/architecture.md) and [threading model](docs/threading-model.md)
- [Migration guide](docs/migration.md) and [adapter API](packages/platform-rust/README.md)
- [Security](SECURITY.md) and [changelog](CHANGELOG.md)

[MIT license](LICENSE)
