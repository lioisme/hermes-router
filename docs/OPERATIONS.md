# Operations

This document covers deployment, data safety, health checks, logs, metrics and
upgrade/rollback. The gateway is a single-process, single-writer SQLite service.

## Deployment options

### Docker

```bash
docker run -d --name hermes-router \
  -p 2017:2017 -v hermes-router-data:/data \
  ghcr.io/lioisme/hermes-router:latest
```

The published image is assembled on a `FROM scratch` base. It contains the
static binary (with rustls embedded trust roots) and the license files; there is
no shell inside. Health checks are HTTP probes against `/ready`.

The repository's source `Dockerfile` uses an Alpine builder and runtime for local
and CI builds. It is not the published artifact.

### Docker Compose

`docker-compose.yml` runs the published image with bind-mounted `./db` and
`./logs` directories, port `2017`, a memory limit and log rotation. The data
directories must be writable by the container user.

### Kubernetes

`k8s/hermes-router.yaml` is a single-replica Deployment with a PVC and `/ready`
probes. Do not scale replicas against one SQLite file. If you need multiple
replicas, the database layer must change; that is outside the supported
single-machine design.

### Magisk (Android)

Flash `hermes-router-magisk-arm64-v8a.zip` or `x86_64` in the Magisk app. The
module starts the gateway on boot and writes to
`/data/adb/hermes-router/server.log`. Optional settings live in
`/data/adb/hermes-router/config.env`. Run
`/data/adb/modules/hermes-router/verify.sh` after boot to check `/ready`.

### Single-machine Docker deploy

`scripts/deploy.ps1` builds the frontend, cross-compiles the static binary,
pushes it to the server, assembles the `FROM scratch` image on the server and
runs a health gate. On failure it rolls back to the previous binary. See
`deploy/README.md` for the server-side layout and manual rollback assets.

The server does not compile or pull the application image during a release.

## Data safety

- One process and one container per `hermes-router.db`.
- WAL mode: concurrent reads, serialized writes. `busy_timeout` waits for the
  writer; it does not make concurrent writers safe.
- The database, `hermes-router.secret` and `hermes-router.jwt-secret` are the
  state that matters. Back them up together.
- `user_sessions` holds one row per login. Each login keeps the newest 100 rows
  per user; logout revokes the current row and `revoke-all` revokes every row.
- `POST /api/v1/admin/backup` creates a consistent database backup.
- `POST /api/v1/admin/restore` restores a backup; the restore is taken over on
  the next startup.
- The master key is not included in database backups. Restoring onto another
  instance requires the same master key.
- Data directories and database files are not caches. Do not delete them to
  “reset” a deployment; use a new database path instead.

## Migration

`hermes-router migrate` is the only supported schema migration path:

- Empty database: create the baseline and seeds (generation 35).
- Existing database: verify the generation, apply upgrade SQL in order, seal the
  new generation. Generations 30→31 (promotion tables), 31→32 (`user_sessions`),
  32→33 (archive file metadata) and 34→35 (binding-token snapshot) are applied in
  order when migrating an older database.
- A database already stamped at the current generation is still checked against
  the baseline: missing promotion objects are recreated by the idempotent repair
  segment, and any remaining structural difference fails the parity check
  instead of being silently accepted.
- `schema_migrations` records the baseline fingerprint and every step checksum.
  Startup verifies those checksums when the ledger is present; a ledger-less
  install is adopted by the next `migrate`.
- The server refuses to start if `PRAGMA user_version` does not match
  `SCHEMA_GENERATION` (32).

Run migrations before serving traffic. Do not run two migrators concurrently.
Back up the database and both key files before migrating; the promotion upgrade
rebuilds `quota_cards` and drops the retired reward/redeem tables.

## Health and readiness

| Endpoint | Meaning |
|---|---|
| `/health` | Process is alive; returns version and embedded-WebUI marker |
| `/ready` | Real database round-trip within 5 s; 503 on failure |
| `/metrics` | Prometheus text; loopback allowed, otherwise token-protected |

Use `/ready` for container and load-balancer probes. `/health` is a static
liveness signal and can stay green when the database is unavailable.
`hermes_router_db_busy_total` counts SQLite BUSY/LOCKED errors (5/6/261/262);
it should stay at 0. A growing value means a write transaction is holding the
single writer longer than `HERMES_ROUTER_DB_BUSY_TIMEOUT_MS`.

## Logs and request IDs

- Destination: `HERMES_ROUTER_LOG_MODE=stdout|file|both` (default `both` when
  `HERMES_ROUTER_LOG_DIR` is set, otherwise `stdout`).
- Structured JSON logs: `HERMES_ROUTER_LOG_FORMAT=json`.
- Daily rolling files live under `HERMES_ROUTER_LOG_DIR`; rotated files are
  removed after `HERMES_ROUTER_LOG_RETAIN_DAYS` (default 14, range 1–90).
- View logs with `docker logs -f hermes-router`, `kubectl logs -f deploy/hermes-router`,
  `journalctl -u hermes-router -f`, or `tail -f /logs/hermes-router.log.*`.
- Every response carries `x-request-id`.
- Admin decision views and usage logs can be joined on the request id.
- Credentials and secrets are redacted; never add a log line that formats a
  credential value.

## Performance and memory

- The release build uses LTO, one codegen unit and stripped symbols.
- The memory gate builds a musl release and asserts idle **private anonymous
  RSS (RssAnon) ≤ 10 MB**. Total VmRSS is reported alongside, but includes the
  embedded frontend binary's file-backed text (≈17–18 MB) and is not the
  application heap budget.
- Deployments set `MIMALLOC_ALLOW_THP=0` and `MIMALLOC_PURGE_DELAY=0`: on a
  host with transparent huge pages set to `always`, mimalloc's 2 MB page
  accounting reports tens of MB of idle private RSS for a small heap.
- The gate pins `TOKIO_WORKER_THREADS=2` for the idle measurement. Worker
  threads (and their allocator heaps) scale with the host core count and the
  blocking pool, so the 10 MB idle figure is a per-target-shape budget.
- `scripts/bench_usage.ps1` builds a million-row usage fixture and checks query
  latency.
- `scripts/validation/perf_layered.mjs`, `memory_gate.mjs` and `cpu_gate.mjs`
  provide repeatable performance readings.
- Performance measurements are only meaningful on the target single-machine
  shape. A shared or loaded host produces environment noise; record it, do not
  change the threshold.

## Data lifecycle

- Long-lived: users, relationships, credentials, wallet/ledger balances,
  configuration, model catalog.
- Count-archived: settled `call_logs`/`call_matches` move to cold
  `NDJSON.gz` files under `HERMES_ROUTER_ARCHIVE_DIR` when the hot row budget
  is exceeded; `archive_state` holds the watermark and `archive_runs` the file
  manifest. Rollup tables are never deleted, so usage KPIs keep their history.
- TTL-released: security audit (`auth_events`, `admin_events`,
  `routing_decisions`, `debug_captures`), marketing (`announcements`,
  `announcement_reads`) and operational rows (verification codes, invite
  codes, expired quota cards/video tasks, terminal wallet holds, payment
  attempts) are purged by the hourly `data_retention` task. Every window is
  configurable through `HERMES_ROUTER_RETENTION_*_DAYS` (see `.env.example`).
- Back up the database **and** the archive directory; the archive is not
  regenerable from the hot database.

## Upgrade and rollback

1. Back up the database and keys.
2. Build and push the new binary.
3. Run `hermes-router migrate` if the schema generation changed.
4. Swap the binary atomically and restart the container.
5. Wait for `/ready`.
6. On failure, restore the previous binary and database snapshot.

Keep at least the previous binary and a database snapshot for each production
upgrade. The deploy scripts automate the rolling binary backup and rollback.
