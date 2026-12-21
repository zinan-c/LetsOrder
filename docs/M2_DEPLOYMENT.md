# M2: PostgreSQL and CloudBase 云托管

## What is in the repository

- The root `Dockerfile` builds the Rust API from the repository root for CloudBase. `backend/Dockerfile` supports tools that can select a nested Dockerfile while keeping the root build context.
- `backend/migrations/` is the PostgreSQL schema. `backend/migrations_sqlite/` retains the old schema only for data export.
- `backend/src/storage/` checks that a writable persistent photo mount exists before production traffic starts.
- `deploy/compose.yaml` provides a local PostgreSQL + backend environment. The Web client remains available during migration.
- `deploy/scripts/sqlite_to_postgres.py` exports a fully migrated SQLite database to PostgreSQL INSERT SQL.

## Local check

Set a local administrator password, then run `docker compose -f deploy/compose.yaml up --build` from the repository root. The service is on port 18080. `/health` is liveness and `/ready` checks PostgreSQL plus the upload mount. The container must be started with an empty or existing `backend/resources/uploads` directory mounted at `/app/resources/uploads`.

For source-level tests, set `LETSORDER_TEST_DATABASE_URL` to a PostgreSQL database whose role can create databases, then run `cargo test -p letsorder-backend`. Each database test creates an isolated temporary database. The CI workflow provisions PostgreSQL automatically.

## Existing SQLite data

Back up the SQLite database and upload directory first. Apply all nine migrations in `backend/migrations_sqlite/` to the SQLite source if it is older. Create a fresh PostgreSQL database with the M2 schema, then export and import:

```bash
python3 deploy/scripts/sqlite_to_postgres.py /path/to/letsorder.db > /private/tmp/letsorder-import.sql
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f /private/tmp/letsorder-import.sql
```

The importer requires empty business tables and uses one transaction. Copy the old `resources/uploads/` files to the private mounted upload directory, keeping filenames unchanged. Do this before switching traffic. Keep the SQL export private because it contains password hashes and session tokens. The importer was checked against a local legacy SQLite database and temporary PostgreSQL database; production data still needs its own dry run.

## CloudBase service setup

1. Provision a CloudBase PostgreSQL instance and note its PostgreSQL protocol connection string. The service must be able to reach it.
2. Create a private CloudBase/COS bucket or private directory. In the cloud hosting service's **存储挂载**, mount it at `/app/resources/uploads` with write access for the container user (UID 10001). Do not enable public object reads; the API already authorizes photo downloads.
3. Build from repository root `.` with the default root `Dockerfile`, set service port to `8080`, and configure `DATABASE_URL`, `LETSORDER_ADMIN_PASSWORD`, and `LETSORDER_ENV=production`. The admin password must be at least 12 characters and differ from the development default.
4. Set the service health endpoint to `/ready`. Check logs and call `/health`, `/ready`, registration, invitation join, menu and photo APIs before routing users.
5. Associate the mini program AppID with this CloudBase environment, then set its environment ID and service name in `miniprogram/src/api/config.ts`. `wx.cloud.callContainer` includes `X-WX-SERVICE` automatically through the client wrapper.

The current Web client requires its own reachable API origin; keep public access enabled only if serving the Web client through this service. For an initial single-instance release, set the service maximum instance count to one: WebSocket broadcasts and login throttling are still process-local. Database writes and the expiry lock transition are idempotent, but real-time fanout and limits need a distributed implementation before scaling horizontally.

CloudBase account resources, credentials, AppID association, COS mount and deployment cannot be created from this repository alone. Container build and mounted COS behavior must be verified in the target CloudBase environment.
