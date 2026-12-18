# Native HTTP dispatch

Build from the workspace root with `bun install --frozen-lockfile` and `bun run build`.
Bun manages the workspace. Node.js loads the local `nestjx.<target>.node` addon. The build
also generates the binding declarations used by the TypeScript wrapper.

```ts
import { createServer } from '@nestjx/native'

const server = createServer({ requestTimeoutMs: 1000 })
server.registerRoute({ method: 'POST', path: '/echo/{id}' })
server.setHandler(async request => ({ status: 200, body: request.body }))
const running = await server.listen(0, '127.0.0.1')
try {
  const url = `http://${running.host}:${running.port}/echo/42`
  const response = await fetch(url, { method: 'POST', body: 'hello' })
  console.log(await response.text(), running.metrics())
} finally {
  await running.stop()
}
```

## Request ownership

1. Each listen call takes the registered handler and a snapshot of routes. The host
   is an IP literal. Tokio owns the listener and Hyper HTTP/1.1 and optional HTTP/2 connections.
   Matchit selects a route by method and path, preferring static segments.
   Parameters stay URL-encoded and the raw query excludes the leading `?`.
2. Rust assigns a per-server ID, checks the declared and streamed body sizes,
   and copies the collected bytes into an owned Node-API Buffer. A bounded
   thread-safe function queues the request on the Node event loop. Only that
   thread invokes JavaScript. Header arrays preserve repeated values.
3. The wrapper awaits the handler Promise. Buffered replies use a single-use
   Tokio oneshot sender where Rust validates response headers and copies the
   response Buffer into owned bytes before Hyper writes them. Streaming replies
   (`StreamableFile`, `@Sse()`) call `startStream()` to open a bounded Tokio
   `mpsc` channel (`streamChannelCapacity`), pausing JS writes under slow-client
   backpressure and propagating Hyper disconnects back to JS immediately via
   `onStreamClose`. Hyper controls framing. Throws, rejections and invalid replies
   produce a generic 500 and increment `failed`. Body data never passes through JSON.

## Capacity and shutdown

Defaults are 1,024 connections, 128 concurrent requests, 1 MiB per request body
and 30 seconds each for header reads and for body collection plus dispatch.
At the connection limit Tokio pauses acceptance. With more than 128 request
permits, admitted requests asynchronously wait for a callback slot under the
existing HTTP deadline, holding both HTTP and JS permits. The slot is released
when the thread-safe call returns, before waiting for the asynchronous reply.
Exhausted request or JS capacity and a full 128-entry Node-API queue still
produce 503. Oversized bodies
produce 413. The body and dispatch deadline produces 504.

A timeout or observed disconnect drops the receiver. Queued callbacks check for
cancellation before invoking the handler. Already-running JavaScript can still
finish. Its result is discarded and its separate JS permit is released on
settlement. A permanently pending, reachable Promise can occupy a permit for
the life of the server. The `active` metric counts HTTP work.
`callbacks` counts held JS permits, including requests waiting for a slot and
late handlers. Read these counters through `adapter.metrics()` while listening.

`stop()` closes the listener, disables keep-alive and sends HTTP/2 GOAWAY.
After `shutdownTimeoutMs` (default 30,000), unfinished connections and streams
are cancelled. The wrapper releases remaining replies and permits on stop. The returned handle retains metrics and supports repeated stops.
