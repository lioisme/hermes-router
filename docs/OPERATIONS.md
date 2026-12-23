# Operations

This document covers deployment, data safety, health checks, logs, metrics and
upgrade/rollback. The gateway is a single-process, single-writer SQLite service.

## Deployment options

### Docker

```bash
docker volume create hermes-router-data
docker run --rm -v hermes-router-data:/data ghcr.io/lioisme/hermes-router:latest migrate
docker run -d --name hermes-router \
  -p 2017:2017 -v hermes-router-data:/data \
  ghcr.io/lioisme/hermes-router:latest
```

The `migrate` run creates the database once; the server itself never creates or
migrates it at runtime. The published image is assembled on a `FROM scratch` base. It contains the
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

- Empty database: create the baseline and seeds (generation 38).
- Existing database: generations 35–37 upgrade along the chain 35→36→37→38 in
  one transaction (35→36 removes hold/outbox/ledger/health storage and adds wallet
  statement anchors; 36→37 moves routing and credential policies onto the rows
  that use them, adds explicit route order and credential scheduling columns, and
  retires `routing_policies`; 37→38 moves the provider egress proxy into an
  encrypted column `provider_instances.proxy_url_cipher` with a masked hint and
  seals legacy `config.proxy_url` values during the same migration). Other
  generations are rejected; restore a matching
  backup or rebuild.
- `--dry-run` runs the same chain inside a transaction and rolls it back, so it
  reports every step without writing.
- There is no migration ledger or checksum table. Server startup checks only
  `PRAGMA user_version` and never writes.
- The server refuses to start if `PRAGMA user_version` does not match
  `SCHEMA_GENERATION` (38).
- `restore` applies an uploaded pending restore only while the server is
  stopped. `retention` runs one explicit retention pass for an external
  scheduler; the server itself has no timers.

Run migrations before serving traffic. Do not run two migrators concurrently.
Back up the database and both key files before migrating.

## Provider egress proxy

Provider instances can carry an egress proxy in `config.proxy_url`; it is sealed
into `provider_instances.proxy_url_cipher` and only a masked `proxy_url_hint`
is returned in list/detail responses. Reading the plaintext requires
`GET /api/v1/admin/provider-instances/{id}/proxy-url/reveal`, which records an
admin audit event.

- HTTP/HTTPS/SOCKS5/SOCKS5H proxies are passed to the driver HTTP stack.
- `vless://` links are terminated in-process by a loopback SOCKS5 bridge that
  starts lazily on the first use and never spawns a background worker. Startup
  is visible as the `vless loopback SOCKS5 bridge started` log line.
- Unsupported or invalid proxy settings fail closed with
  `proxy_misconfigured` (bad link/proxy) or `proxy_unsupported` (known but not
  carried). Check the instance configuration; the gateway never silently
  connects directly.
- REALITY clients present an `X25519MLKEM768` key share and are interoperable
  with current Xray-core and sing-box servers (CI runs both as test servers).
  Vision (`flow=xtls-rprx-vision`) works over TLS 1.3 or REALITY on RAW/TCP and
  switches to direct copy on inner TLS 1.3 records. Links carrying `pqv` are
  rejected with `proxy_unsupported`.

## Health and readiness

| Endpoint | Meaning |
|---|---|
| `/health` | Process is alive; returns version and the `webui` marker (`embedded`, `static-dir`, `missing` or `disabled`) |
| `/ready` | Real database round-trip within 5 s; 503 on failure |
| `/metrics` | Prometheus text; loopback allowed, otherwise token-protected |

Set `HERMES_ROUTER_WEBUI_ENABLED=false` (compose `WEBUI_ENABLED`) for a
frontend-only deployment: document routes answer JSON 404, `/health` reports
`webui: "disabled"`, and the REST API is unaffected.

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

- Long-lived: users, relationships, credentials, wallet balances,
  configuration, model catalog.
- Count-archived: settled `call_logs`/`call_matches` move to cold
  `NDJSON.gz` files under `HERMES_ROUTER_ARCHIVE_DIR` when the hot row budget
  is exceeded; `archive_state` holds the watermark and `archive_runs` the file
  manifest. Rollup tables are never deleted, so usage KPIs keep their history.
- TTL-released: security audit (`auth_events`, `admin_events`,
  `routing_decisions`, `debug_captures`), marketing (`announcements`,
  `announcement_reads`) and operational rows can be purged by an explicit
  maintenance call. Windows are configurable through
  `HERMES_ROUTER_RETENTION_*_DAYS`. The server does not run a retention worker.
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
