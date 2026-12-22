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

1. In a CloudBase environment with shared PostgreSQL, apply `backend/migrations/0001_initial.sql` and `0003_cloudbase_auth_rpc.sql` through `0010_cloudbase_account_recommendations_rpc.sql` in order using the PostgreSQL SQL editor. Apply `0002_cloudbase_rpc_probe.sql` too if the connection probe is absent. The shared instance does not provide a TCP `DATABASE_URL`. Existing environments already at `0009` only need to apply `0010` before deploying the matching backend release.
2. Build from repository root `.` with the default root `Dockerfile`, and set the service port to `8080`. Set `LETSORDER_DATABASE_BACKEND=cloudbase_rpc` and a nondefault `LETSORDER_ADMIN_PASSWORD` of at least 12 characters. Provide `CLOUDBASE_ENV_ID` and `CLOUDBASE_API_KEY`, or use the CloudBase-injected `TCB_ENV` and `CLOUDBASE_APIKEY`. No `DATABASE_URL` is needed in this mode. The image already sets `LETSORDER_ENV=production`.
3. Set the health endpoint to `/ready`, deploy, then check `/health`, `/ready`, registration, invitation join, menu and rating APIs. The CloudBase deployment details and photo setup are in [`deploy/cloudbase/README.md`](../deploy/cloudbase/README.md).
4. To enable photos, create a private CloudBase/COS bucket or directory and mount it at `/app/resources/uploads` in the service's **存储挂载** with write access for container UID 10001. Keep public object reads disabled. Only after the mount works, set `LETSORDER_ENABLE_PHOTOS=1` and redeploy; startup checks that the path is writable.
5. Associate the mini program AppID with this CloudBase environment, then set its environment ID and service name in `miniprogram/src/api/config.ts`. `wx.cloud.callContainer` includes `X-WX-SERVICE` through the client wrapper.

For a standard or dedicated PostgreSQL instance with a protocol connection string, use `LETSORDER_DATABASE_BACKEND=tcp` and configure `DATABASE_URL` instead. The TCP mode requires a writable persistent upload mount at startup.

The CloudBase RPC routes cover the mini program's business APIs, account settings, member management, and chef dish recommendations. WebSocket endpoints still return 501 in this mode; keep any Web client that requires WebSocket live updates on TCP mode. For an initial single-instance release, set the service maximum instance count to one: login throttling is process-local and needs a distributed implementation before scaling horizontally.

CloudBase account resources, credentials, AppID association, COS mount and deployment cannot be created from this repository alone. Container build and mounted COS behavior must be verified in the target CloudBase environment.
