# Architecture

Hermes Router is a single Rust binary that serves an HTTP API, an embedded web
console and the inference gateway from one process. This document describes the
current code, not a roadmap.

## Process model

- Binary: `hermes-router-server` (`rust/interface/server`), installed as
  `hermes-router`.
- Runtime: Tokio + Axum. The global allocator is mimalloc.
- Persistence: one SQLite database in WAL mode. The connection pool
  (`DB_MAX_CONNECTIONS`, default 8) serves concurrent readers; writes serialize
  and short write transactions never overlap. There are no background writers
  or timers. One process and one container per database. SQLite execution helpers live in
  the host `hermes-router-db` adapter; `hermes-core-data` keeps only
  dialect-neutral row and page types. A PostgreSQL DSN is recognized but its
  backend is not enabled in this build.
- Frontend: the Vue build in `webui/dist` is embedded with `rust-embed` at
  compile time. `STATIC_DIR` can override it at runtime with a filesystem
  directory.
- Version: `[workspace.package].version` in the root `Cargo.toml`;
  `/health` exposes `env!("CARGO_PKG_VERSION")`.

The standalone binary accepts `--db`, `--config`, `--bind`, `--port`,
`--public-base-url`, `--console-base-url` and repeatable `--trusted-proxy`
flags. Its subcommands are `migrate` (one-shot schema initialization/migration;
needed before first start because the server never creates or migrates the
database at runtime), `restore` (apply an uploaded restore while stopped) and
`retention` (one explicit retention pass).
Precedence is CLI arguments > environment variables > config file > defaults.

## Workspace map

The host workspace has 24 members:

| Area | Crates |
|---|---|
| Drivers | `driver-bundle`, 5 `drivers/vendors/*` crates, `drivers/marketing` |
| Foundation | `account`, `identity-types`, `commerce`, `db`, `invite`, `reward`, `oauth`, `mailer` |
| Core | `core/usage-sqlite` |
| Interface | `api` (gateway), `platform`, `platform-core`, `iam`, `http-auth`, `server` |
| Assembly | `assembly/bootstrap` |
| Kit | `platform-kit` |

The public `hermes-driver` repository contributes 17 vendor crates through
`hermes-driver-bundle`; it is pinned separately by
`.github/hermes-driver-revision`.

Fourteen additional crates come from the sibling `hermes-core` repository:
thirteen capability crates (primitives, AI lexicon, data, pricing, routing,
usage, model catalog, driver contracts, four protocol crates and driver support)
plus the `kit` facade. The host consumes them with relative path dependencies
pinned by `.github/hermes-core-revision`.

## Startup sequence

`rust/assembly/bootstrap/src/lib.rs` performs the boot steps in order:

1. Acquire the exclusive `{db}.lock` lease. A second process on the same
   database exits instead of competing for the write lock.
2. Resolve the master key and JWT signing key.
3. Verify the database exists and `PRAGMA user_version` equals `SCHEMA_GENERATION`
   (40). Missing/drifted databases must be initialized or restored offline with
   `hermes-router migrate`.
4. Open the SQLite pool, load read-only configuration, build the driver fleet
   and assemble the Axum application.
5. Serve traffic. No worker, scheduler, timer, restore takeover or startup seed
   write runs in the server process.

## HTTP surfaces

The router is assembled in `rust/interface/api/src/lib.rs`.

| Surface | Examples | Auth |
|---|---|---|
| Inference | `/v1/chat/completions`, `/v1/responses`, `/v1/messages`, `/v1beta/*`, `/v1/images/*`, `/v1/embeddings`, `/v1/audio/*`, `/v1/videos`, `/v1/rerank` | `GatewayAuth` (JWT or API key) |
| User API | `/api/v1/usage/*`, `/api/v1/keys`, `/api/v1/provider-instances`, `/api/v1/wallet`, `/api/v1/payment/*`, `/api/v1/rewards`, `/api/v1/catalog/*` | JWT or API key depending on the route |
| Admin API | `/api/v1/admin/*` | Admin JWT |
| Identity | `/api/v1/auth/*` | Public, JWT, or one-time callback token |
| Public | `/health`, `/ready`, `/metrics`, `/api/v1/public/*`, `/manifest.webmanifest`, `/robots.txt`, `/sitemap.xml` | None or metrics token |
| Payment notify | `/payments/notify/{provider_id}` | Provider signature |

The inference surface supports bearer tokens, `x-api-key`, `x-goog-api-key` and
the `?key=` query parameter. Unknown `/v1/*` paths return an OpenAI-shaped
`Unrecognized request URL` error instead of falling back to the SPA.

## Domain ownership

The host owns every business domain and every table:

- Identity: users, per-user sessions (`user_sessions`), JWT, API keys, login
  throttling, OAuth identities, audit events.
- Commercial: user wallet, wallet statement, top-ups, payment providers,
  withdrawals and receivables.
- Supply: provider instances, provider credentials, upstream OAuth flows,
  channels, endpoints, upstream models, platform models, routes, routing
  policies, model catalog, price versions.
- Messaging: mail senders, delivery records, templates, announcements.
- Promotion: gifts, tasks, activities, gift codes, claims, gift issues and
  quota cards. Invites live in their own domain.
- Analytics: call logs, matches, hourly and dimension rollups (maintained in the
  same transaction as each fact row); cold archive runs only on explicit admin
  or CLI requests.

The core repository owns only reusable, business-neutral crates. It contains no
SQL schema, no business tables, no HTTP server and no billing or permission
policy. See [CORE_BOUNDARY.md](CORE_BOUNDARY.md).

## Persistence

The schema baseline is `rust/db/schema_baseline.sql`; the generation constant is
`SCHEMA_GENERATION = 40` in `rust/interface/api/src/db_init.rs`. An empty
database is initialized from the baseline and seeds. An existing database must
match the generation exactly; supported upgrades are the chain 35→36→37→38→39→40, applied
only through the migration command. There is no migration ledger or checksum table.

Important table groups:

- `users`, `user_sessions`, `api_keys`, `auth_events`, `login_throttle`, `oauth_*`
- `channels`, `channel_endpoints`, `channel_credentials`
- `provider_instances`, `provider_credentials`
- `physical_models`, `virtual_models`, `virtual_model_routes`
- `wallets`, `wallet_transactions`, `wallet_topups`,
  `withdrawal_orders`
- `invite_codes`, `invite_relations`, `gifts`, `gift_models`, `tasks`,
  `activities`, `activity_tasks`, `activity_claims`, `gift_code_batches`,
  `gift_codes`, `gift_code_claims`, `gift_issues`, `quota_cards`
- `mail_senders`, `mail_outbox` (delivery records), `mail_templates`, `announcements`
- `call_logs`, `call_matches`, `usage_rollup_*`, `archive_state`, `archive_runs`
- `system_settings`, `error_registry`, `error_rules`, `debug_captures`

Call facts and wallet/quota movement commit in the request's terminal
transaction. There is no settlement outbox, persisted hold table, double-entry
ledger or background economy worker; in-flight reservations are request-scoped
memory only.

## In-process state

- Settings are loaded into an arc-swapped snapshot; snapshot-backed settings
  hot-reload without a restart. Startup-only settings (body limits and upstream
  connect timeout) are read once during assembly and report `restart_required`.
- The driver registry is built once at boot from inventory registrations. The
  bundle crate only forces link-time visibility.
- Credential enable/disable is durable configuration. Failure handling and
  failover are per-request only; no route/credential cooldown or health table
  exists. Per-credential concurrency/RPM/TPM windows are process-local provider
  scheduling state, and guardrail policies are compiled from database config
  without background workers.
- Logging uses `tracing` with optional JSON output and daily rolling files.
  `/metrics` exposes Prometheus text; loopback is allowed, remote access requires
  the configured bearer token.

## Deployment shape

The release artifacts are static musl binaries for Linux, native binaries for
macOS and Windows, Android binaries with `libc++_shared.so`, two Magisk modules
and multi-arch Docker images. The published container image is assembled from
prebuilt binaries on a `FROM scratch` base; the source `Dockerfile` is for local
and CI builds and uses an Alpine runtime.

Single-machine deployment is the supported form. A single SQLite writer means a
single gateway process per database; horizontal scaling requires a shared
database layer that is not part of this repository.
