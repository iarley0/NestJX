# Configuration and overload

Pass limits to the adapter when creating the app. These are the defaults per listener.

```ts
const adapter = new RustAdapter({
  maxConnections: 1024,
  maxConcurrentRequests: 128,
  requestTimeout: 30_000,
  maxBodySize: 1_048_576,
})
```

| Option | Unit | Minimum | What the limit controls |
| --- | --- | ---: | --- |
| `maxConnections` | TCP connections | 1 | Accepted sockets, including idle keep-alive connections |
| `maxConcurrentRequests` | requests | 1 | Both active HTTP work and outstanding JavaScript callbacks |
| `requestTimeout` | milliseconds | 1 | Separate deadlines for reading headers and for collecting the body plus dispatch. Also bounds shutdown draining. |
| `maxBodySize` | bytes | 0 | Declared and streamed request bodies. Zero accepts only empty bodies. |

All four options require integers up to 4,294,967,295. Omit unused keys. Explicit `undefined`, `null`, numeric strings, fractions, `NaN`, infinity and values outside the range raise a `RangeError` naming the option. Unknown names and invalid options containers raise a `TypeError`. The constructor takes a snapshot, so subsequent changes to the input object have no effect. Convert environment strings explicitly before passing them in.

## Why a server with free connections can return 503

At 1,024 connections the listener pauses accepting sockets until one closes. Clients may wait in the OS backlog or time out. Idle keep-alive sockets use connection slots without holding request permits.

With 200 open connections and 128 requests still reading bodies or awaiting responses, a 129th simultaneous request gets HTTP 503 before Nest runs. Increasing `maxConnections` alone leaves that threshold unchanged. Two separate permit pools use the same `maxConcurrentRequests` setting.

- Rust acquires an HTTP permit before reading the body. It releases the permit when dispatch ends, times out or is cancelled.
- Before entering Node-API, Rust reserves capacity for JS work. A running callback can hold this permit after a disconnect or timeout until the handler settles. Exhausting either pool returns 503.
- The Node-API queue has 128 slots. With more than 128 permits, admitted requests can wait asynchronously for a slot within their deadline. A full queue reported by Node-API can still produce 503.

A body over the limit produces 413, an oversized request head can produce 431, and exceeding the body and dispatch deadline produces 504. These native errors and 503 responses bypass Nest exception filters. A timed-out write can still finish in JavaScript. Retry only operations safe to repeat.

## Tuning in production

Size connections for keep-alive reuse, proxy connection pools and file descriptor budgets. Load test with representative bodies and downstream latency. Compare `adapter.metrics()` fields `connections`, `active`, `callbacks` and `timedOut` with HTTP status counts, p95/p99 latency, CPU, memory and database pool wait time. The `rejected` counter includes other native errors besides 503.

If requests reach 128 while CPU, memory and downstream services have headroom, try 192 or 256 permits and repeat the test. If latency or pool waits grow, reduce admission or scale out. Both requests and replies are buffered. Budget for concurrent bodies and JS allocations, and set proxy timeouts to allow for the server deadline.

## Native binary loading

The loader uses the local `nestjx.<target>.node` when present. Otherwise it loads the matching optional package, for example `@nestjx/native-linux-x64-gnu`. A missing, unloadable or incompatible binding fails at import with the OS, architecture, matching package and rebuild instructions. On Linux the runtime report identifies glibc as `gnu` and its absence as `musl`. There is no Express or Fastify fallback.

Install with optional dependencies enabled on the deployment platform. Avoid copying `node_modules` between libc variants or architectures. Keep the binary package version aligned with `@nestjx/native`. For a source checkout run `bun install --frozen-lockfile` and `bun run build`. See [local and pending targets](../README.md) and [request ownership](threading-model.md).
