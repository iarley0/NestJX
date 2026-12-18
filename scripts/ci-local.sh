#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ -z "${POSTGRES_URL:-}" ]]; then
  if docker compose version >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
    export POSTGRES_PORT=0
    compose=(docker compose -p "nestjx-ci-$$" -f examples/postgres-api/docker-compose.yml)
    trap '"${compose[@]}" down --volumes' EXIT
    "${compose[@]}" up -d --wait
    address=$("${compose[@]}" port postgres 5432)
    export POSTGRES_URL="postgres://nestjx:nestjx@$address/nestjx"
  else
    echo 'Docker Compose unavailable. Set POSTGRES_URL to run the live PostgreSQL test.' >&2
  fi
fi

bash scripts/ci.sh
