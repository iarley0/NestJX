# Request lifecycle in v0.1.0

```mermaid
flowchart TD
  client[HTTP/1.1 client] --> listener[Tokio listener and Hyper parser]
  listener --> capacity[Request permit and header checks]
  capacity --> router[Matchit method and path lookup]
  router --> body[Bounded body collection]
  body --> queue[Node-API thread-safe callback]
  queue --> adapter[RustAdapter on Node.js]
  adapter --> middleware[Parse request and run middleware]
  middleware --> proxy[Nest route proxy or not-found handler]
  proxy --> lifecycle[Guards, interceptors, pipes, controller and DI]
  lifecycle --> reply[RustResponse]
  proxy --> filters[Nest exception filters]
  lifecycle --> filters
  filters --> reply
  middleware -->|early response| reply
  reply --> bridge[Single-use native reply]
  bridge --> hyper[Hyper response writer]
  hyper --> client
  capacity -->|rejection| hyper
  body -->|limit or deadline| hyper
```

## Ownership

- `nestjx-core` defines requests, responses, limits, errors and counters. `nestjx-http` owns the Tokio listener, Hyper connections and HTTP permits. Hyper bounds the head, including the start line, to 16 KiB. Its default header count limit is 100.
- `nestjx-router` uses one Matchit tree per method. The adapter translates whole `:name` segments and registers implicit HEAD paths at bind time. It opts into forwarding misses to Nest. A miss still has to pass the native body limit.
- `nestjx-napi` and `@nestjx/native` exchange owned data with a bounded thread-safe callback and a one-shot response channel. Both directions copy body bytes. Rust workers never call controllers.
- `@nestjx/platform-rust` implements Nest's `AbstractHttpAdapter`. Nest registers handler proxies before listening. The adapter decodes parameters, parses bodies and runs matching middleware before invoking the selected proxy. Nest constructs request contexts, performs authorization and validation, resolves Observables and handles exceptions. A middleware that ends the response stops this sequence.
- `RustResponse` buffers a single status, ordered header values and a body. The native bridge validates the reply again. Hyper controls framing. A native parse error, overload or deadline can end a request outside Nest's filters and CORS middleware.

## Capacity and shutdown

At the connection limit the accept loop waits. A full request or JS semaphore or a full callback queue yields 503. The header read timeout is separate from the deadline for collecting the body and waiting for dispatch. Expiration during dispatch yields 504. Disconnects and timeouts discard late replies, while running JavaScript can still perform side effects.

Calling `app.close()` runs Nest shutdown hooks and closes the native listener. Hyper drains in-flight connections within the shutdown deadline. See the [threading model](threading-model.md) for permit lifetimes and native metrics.
