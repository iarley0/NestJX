#!/usr/bin/env bash
set -euo pipefail
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
bun install --frozen-lockfile
bun run build
bun run typecheck
bun run lint
bun run --cwd packages/native build:release
