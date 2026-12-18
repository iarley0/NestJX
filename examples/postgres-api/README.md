# PostgreSQL API

Run these commands from the repository root with Docker Compose installed. The PostgreSQL 17 container binds to loopback and runs [init.sql](init.sql) when initializing an empty data directory. The sample credentials are for this disposable database only.

```sh
bun install --frozen-lockfile
bun run build
export POSTGRES_PORT=25432
docker compose -f examples/postgres-api/docker-compose.yml up -d --wait
export POSTGRES_URL="postgres://nestjx:nestjx@127.0.0.1:${POSTGRES_PORT}/nestjx"
bun run test:e2e
bun run --cwd examples/postgres-api start
```

The API listens on port 3003. Try `GET /health`, `POST /items` with a JSON body such as `{"name":"apple"}`, then `GET /items` or `GET /items/1`. The `pg` pool uses `POSTGRES_URL`, then `DATABASE_URL`, then the Compose defaults on port 5432. For your own database, apply the schema first.

The health test always runs. The live test requires `POSTGRES_URL` pointing to a test database. It inserts an item via HTTP, reads it by ID and in the list, then deletes that row using a parameterized query. Sequence values advance. Without that variable, tests run without database queries.

Stop the app with Ctrl+C and run `docker compose -f examples/postgres-api/docker-compose.yml down`.
