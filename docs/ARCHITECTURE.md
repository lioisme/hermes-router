# Architecture

Hermes Router is a single Rust binary that serves an HTTP API, an embedded web
console and the inference gateway from one process. This document describes the
current code, not a roadmap.

## Process model

- Binary: `hermes-router-server` (`rust/interface/server`), installed as
  `hermes-router`.
- Runtime: Tokio + Axum. The global allocator is mimalloc.
- Persistence: one SQLite database in WAL mode. Concurrent reads, serialized
  writes. One process and one container per database. Every transaction that
  will write starts with `BEGIN IMMEDIATE` (`db_write_discipline.mjs`); archive
  and cascade deletes run in bounded chunks so the single writer is not held
  for a whole table pass. SQLite execution helpers live in the host
  `hermes-router-db` adapter; `hermes-core-data` keeps only dialect-neutral row
  and page types. A PostgreSQL DSN is recognized but its backend is not enabled
  in this build (`sqlite_boundary.mjs` is a ratchet against new coupling).
- Frontend: the Vue build in `webui/dist` is embedded with `rust-embed` at
  compile time. `STATIC_DIR` can override it at runtime with a filesystem
  directory.
- Version: `[workspace.package].version` in the root `Cargo.toml`;
  `/health` exposes `env!("CARGO_PKG_VERSION")`.

The standalone binary accepts `--db`, `--config`, `--bind`, `--port`,
`--public-base-url` and repeatable `--trusted-proxy` flags. It has one
subcommand, `migrate`, for one-shot schema migration of existing databases.
Precedence is CLI arguments > environment variables > config file > defaults.

## Workspace map

The host workspace has 24 members:

| Area | Crates |
|---|---|
| Drivers | `driver-bundle`, 5 `drivers/vendors/*` crates, `drivers/marketing` |
| Foundation | `account`, `identity-types`, `commerce`, `ledger`, `invite`, `reward`, `oauth`, `mailer` |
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
3. Complete any pending restore takeover.
4. Run the data-fork guard.
5. Verify `PRAGMA user_version` equals `SCHEMA_GENERATION` (35).
6. Open the SQLite pool and seal the installation marker.
7. Rebuild the error-contract registry.
8. Ensure the ledger system categories and record administrator policy.
9. Build the driver fleet from the inventory registrations. The bootstrap picks
   HTTP/1.1 or HTTP/2 clients and TLS-verify on/off variants per manifest.
10. Load runtime settings: settings snapshot, compression switch, trusted
    proxies, redeem-code backfill, mail sender pool, account-block windows,
    template overrides, OAuth registry, client/vendor identification tables.
11. Build the Axum application.
12. Start the mail outbox worker (30-second tick).
13. Start the settlement worker (second-level outbox drain).
14. Start the archive worker (hourly count and retention passes).
15. Start the maintenance scheduler (60-second and 3600-second lanes).
16. Serve traffic with a 3-second connection drain and a 2-second usage flush on
    shutdown.

Migrations run before the server accepts traffic. Changing journal mode at
runtime is not supported.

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
- Commercial: user wallet, wallet transactions, holds, top-ups, payment
  providers, gift-code escrow, withdrawals, receivables, double-entry ledger.
- Supply: provider instances, provider credentials, credential health, upstream
  OAuth flows, channels, endpoints, upstream models, platform models, routes,
  routing policies, model catalog, price versions.
- Messaging: mail senders, mail outbox, templates, announcements.
- Promotion: gifts, tasks, activities, gift codes, claims, gift issues and
  quota cards. Invites live in their own domain.
- Analytics: call logs, matches, hourly and dimension rollups (maintained in the
  same transaction as each fact row), plus the hourly cold-archive worker.

The core repository owns only reusable, business-neutral crates. It contains no
SQL schema, no business tables, no HTTP server and no billing or permission
policy. See [CORE_BOUNDARY.md](CORE_BOUNDARY.md).

## Persistence

The schema baseline is `rust/db/schema_baseline.sql`; the generation constant is
`SCHEMA_GENERATION = 35` in `rust/interface/api/src/db_init.rs`. An empty
database is initialized from the baseline and seeds. An existing database must
match the generation exactly; upgrade SQL is applied only through the migration
command. Generations 30→31 (promotion tables: gifts, tasks, activities, gift
codes, gift issues), 31→32 (per-session `user_sessions`) and 32→33 (archive file
metadata) are applied in order.

Important table groups:

- `users`, `user_sessions`, `api_keys`, `auth_events`, `login_throttle`, `oauth_*`
- `channels`, `channel_endpoints`, `channel_credentials`
- `provider_instances`, `provider_credentials`, `provider_credential_health`
- `physical_models`, `virtual_models`, `virtual_model_routes`,
  `virtual_model_route_health`, `routing_policies`
- `wallets`, `wallet_transactions`, `wallet_holds`, `wallet_topups`,
  `withdrawal_orders`
- `ledger_accounts`, `ledger_balances`, `ledger_entries`, `ledger_transactions`
  (system accounting categories only; no platform wallet)
- `invite_codes`, `invite_relations`, `gifts`, `gift_models`, `tasks`,
  `activities`, `activity_tasks`, `activity_claims`, `gift_code_batches`,
  `gift_codes`, `gift_code_claims`, `gift_issues`, `quota_cards`
- `mail_senders`, `mail_outbox`, `mail_templates`, `announcements`
- `call_logs`, `call_matches`, `usage_rollup_*`, `archive_state`, `archive_runs`
- `system_settings`, `error_registry`, `error_rules`, `debug_captures`

`settlement_outbox` is the live asynchronous settlement queue: the request
transaction enqueues one intent and the economy worker posts wallet/ledger rows
in a separate transaction. The retired `ledger_holds` table has been removed.

## In-process state

- Settings are loaded into an arc-swapped snapshot; snapshot-backed settings
  hot-reload without a restart. Startup-only settings (body limits and upstream
  connect timeout) are read once during assembly and report `restart_required`.
- The driver registry is built once at boot from inventory registrations. The
  bundle crate only forces link-time visibility.
- Credential health, cooling timers and in-flight counters live in process
  memory and are persisted where required (for example credential health).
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
