# Contributing

Use Node.js 24, Bun 1.4.5, stable Rust with rustfmt and Clippy, and Clang on Linux. Install from the root with `bun install --frozen-lockfile`. Keep `bun.lock` and `Cargo.lock` in sync with manifest changes.

## Local checks

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
bun run build
bun run typecheck
bun run lint
bun run test
```

The build generates the platform-specific addon, binding declarations, TypeScript packages and example. Rebuild before running HTTP tests after source changes. Vitest loads the compiled packages for end-to-end, compatibility and stress tests. To focus on one suite run `bun run test tests/compatibility` or `bun run test tests/stress`.

Keep changes focused. Include a failing regression case for a bug and a real HTTP test for each compatibility claim. Exercise rejected requests as well as successful responses. Preserve the official Nest handler chain, bounded native work and explicit errors for unavailable features. Update the [matrix](docs/compatibility.md) and [changelog](CHANGELOG.md) as needed.

Use English and Conventional Commits. Include the checks you ran in the pull request. For performance claims include the command, raw [benchmark](docs/benchmarks.md) output and environment. Follow the [security policy](SECURITY.md) for sensitive findings.
