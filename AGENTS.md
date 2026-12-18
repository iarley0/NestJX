# CLAUDE.md — NestJX Engineering Guidelines

## Project Overview

**NestJX** (*"The NestJS you love. Powered by Rust."*) is an independent, community-built, open-source native Rust HTTP platform for existing NestJS applications (`@nestjx/platform-rust`).

- **Core mission:** Preserve the official NestJS developer experience (TypeScript, controllers, services, modules, decorators, DI, guards, pipes, interceptors, exception filters) while moving HTTP networking, parsing, routing, connection management, and backpressure into a native Rust core connected via Node-API (`NAPI-RS`).
- **Not a new framework:** Do not build a NestJS clone or replace Node.js in `v0.1.x`. Always integrate with the official NestJS `AbstractHttpAdapter`.
- **Long-term vision:** See `docs/plan.md` for full roadmap context, but strictly implement only the current phase requested by the user. Prioritize a working, tested `v0.1.0` over unfinished future roadmap items.

## Target Request Lifecycle

```text
HTTP Client
  -> Native Rust HTTP Server (Hyper + Tokio)
  -> Rust Router (Matchit)
  -> Request Validation & Resource Limits
  -> Node-API Bridge (NAPI-RS, async thread-safe dispatch)
  -> NestJX HTTP Adapter (@nestjx/platform-rust)
  -> Official NestJS Request Lifecycle (Guards, Pipes, Interceptors, Filters)
  -> Application Controller & Services (Node.js)
  -> Response Bridge
  -> Native Rust HTTP Response
  -> HTTP Client
```

- Rust owns the HTTP listener and connection lifecycle.
- Node.js executes NestJS application logic.
- Incoming HTTP requests must never depend on Express or Fastify.

## Engineering & Security Principles

- **Compatibility first:** Every registered NestJS route must flow through the official framework lifecycle. Never invoke controller methods directly in a way that bypasses guards, pipes, interceptors, exception filters, or authorization.
- **No silent fallbacks:** If the native binary is unavailable/incompatible or an operation is unsupported (e.g., APIs assuming a Node.js `net.Server`), fail clearly with an actionable error. Never silently fall back to Express or Fastify.
- **Safe Rust by default:** Avoid `unsafe` unless strictly necessary, documented, reviewed, and tested. Never use panic-based error handling in request paths.
- **Bounded resources & backpressure:** Enforce configurable body size limits, request timeouts, max concurrent connections/requests, and bounded queues. Avoid unbounded channels, unbounded allocations, and blocking Tokio worker threads.
- **Thread safety across NAPI-RS:** Never assume V8 or JavaScript objects can be accessed directly from arbitrary Rust threads. Use supported NAPI-RS thread-safe callbacks, resolve async JS Promises properly, handle cancellation/client disconnects, safely ignore late responses after timeout/cancellation, preserve repeated headers (especially `Set-Cookie`), and release native/callback resources on shutdown.
- **Security by default:** Use established HTTP parsing libraries (`hyper`, `http-body-util`, `bytes`)—never write a custom HTTP parser. Protect against oversized bodies, slow clients, malformed HTTP, request smuggling, double responses, and connection/memory leaks. Never expose internal stack traces in production responses.
- **Honesty & measurement:** Never implement fake functionality, placeholder stubs presented as working features, invented package versions, or fabricated benchmark results. Never claim zero-copy unless implemented and verified. Never mark a NestJS feature as supported without automated test evidence.

## Monorepo & Toolchain Conventions

- **Workspace structure:** Hybrid monorepo using **Cargo Workspaces** (`crates/*`) and **pnpm Workspaces** (`packages/*`, `examples/*`, `benchmarks/*`).
- **Languages & standards:** Stable Rust, supported Node.js LTS, TypeScript `strict: true`, MIT license, Conventional Commits.
- **Code & docs language:** English for all source code, comments, commit messages, public APIs, and repository documentation.
- **Dependencies:** Verify real, mutually compatible dependency versions against official docs/registries. Pin compatible versions and generate real lockfiles (`Cargo.lock`, `pnpm-lock.yaml`). Avoid unnecessary dependencies.
- **No empty scaffolding:** Only create crates, packages, or directories that are actively implemented in the current phase or explicitly requested.

## Verification & Workflow Rules

1. Inspect existing repository files, installed toolchains, and dependency versions before making changes.
2. Build and test incrementally after each meaningful step—do not wait until the end.
3. Before finishing any task, run and verify real execution output for:
   - Rust: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
   - Native addon build (`packages/native` via `@napi-rs/cli`)
   - TypeScript: typecheck, lint, unit tests, and **real HTTP end-to-end tests** against the compiled native server (never rely solely on mocked native bindings).
4. If an environment limitation blocks a step, report the exact blocker honestly and complete all remaining feasible work—never hide failures or fabricate passing output.
