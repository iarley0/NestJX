# Migrating a NestJS API

## Check the application first

Start with a NestJS 12.7.2 application and its existing HTTP tests. Inventory middleware, request and response types, route patterns, uploads, health checks, WebSockets and shutdown behavior. Compare them with the [tested surface](compatibility.md). Keep the current adapter available for rollback until your application passes the same checks on both servers.

## Test an unpublished release candidate

Use Node 24 and the [Bun workspace](../README.md). From the repository root run the following commands with Bash, npm and tar available.

```sh
bun install --frozen-lockfile
bun run build
bun run --cwd packages/native build:release
bun run test:consumer
```

The smoke test packs the adapter, native wrapper and current platform binary. It rejects local dependency specifiers and installs the adapter tarball in a temporary directory outside the workspace. Bun overrides resolve the unpublished native dependency and its matching optional package to their tarballs. Registry 404 warnings for the six other unpublished optional targets are expected. The test checks missing and incompatible binaries, GET, JSON POST and listener shutdown on Node and Bun, then removes the temporary directory. This passed locally on Linux x64 GNU. A registry install still needs verification after publication.

For your own ESM application, keep the NestJS common and core peer versions aligned (`^12.7.2`) and include `reflect-metadata` and `rxjs`. Install all three matching tarballs using the [consumer manifest pattern](../scripts/consumer-smoke.sh). Use the binary built for the deployment OS, architecture and libc. Keep optional dependencies enabled.

## Change the bootstrap

```ts
import 'reflect-metadata'
import { ValidationPipe, VersioningType } from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from '@nestjx/platform-rust'
import { AppModule } from './app.module.js'

const app = await NestFactory.create(AppModule, new RustAdapter())
app.setGlobalPrefix('api')
app.enableVersioning({ type: VersioningType.URI })
app.useGlobalPipes(new ValidationPipe({
  transform: true,
  whitelist: true,
  forbidNonWhitelisted: true,
}))
app.enableShutdownHooks()
await app.listen(3000, '127.0.0.1')
```

Keep the prefix, version scheme and pipe settings consistent with your API. The example assumes URI-versioned controllers. DTO validation requires decorated classes, `class-validator` and `class-transformer`. Enable `experimentalDecorators` and `emitDecoratorMetadata` in the application compiler. If a transform strips metadata, supply an explicit `expectedType` on the parameter pipe as in the [lifecycle fixture](../tests/compatibility/lifecycle.test.ts).

## Adapt HTTP-specific code

- Prefer controller return values and Nest decorators. For manual access, use `RustRequest` and `RustResponse`. Call `send()` once. Use `@Res({ passthrough: true })` when Nest should serialize the result.
- Register one middleware per `app.use()` call before listening. Use `next()`, `next(error)` or end the response. Mount paths leave the original URL intact. The adapter parses bodies before middleware. Use `rawBody: true` for the original bytes.
- Use static, case-sensitive paths and whole named parameters. Check trailing slashes, encoded segments, implicit HEAD, prefix exclusions and versioned routes in your tests. Query values are flat and repeated keys become arrays.
- Read cookies with Nest decorators and write them through the HTTP adapter. Pass trusted signing material through Nest's cookies option. Use an explicit origin allowlist when enabling credentialed CORS.
- Pass an IP address to `listen`. Port 0 and `await app.getUrl()` work for integration tests. Socket-based test helpers, peer IP lookup, TLS and streamed responses require a different deployment or adapter.
- Set native limits to suit the application. The defaults and tuning guidance for native 413, 431, 503 and 504 responses are in [configuration](configuration.md). These responses are outside the normal Nest error schema. Verify that retries cannot duplicate writes after a timeout.

## Roll out

Run positive and negative authorization tests, invalid DTOs, overload and graceful shutdown against the built application. Compare latency, resource use and errors under your workload. To roll back, restore the previous adapter bootstrap and its middleware configuration, then redeploy. Missing native bindings fail at startup.
