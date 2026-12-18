# Configuration

The server reads configuration from CLI arguments, environment variables and an
optional JSON config file. Precedence is:

**CLI arguments > environment variables > config file > defaults.**

`.env.example` documents the regular runtime keys with their defaults. A missing
value is never fatal: an empty data directory is initialized on first start, and
the JWT/master keys are generated and persisted automatically.

## CLI

```
hermes-router [OPTIONS]
hermes-router migrate [OPTIONS]
```

| Flag | Overrides | Default |
|---|---|---|
| `--db <path>` | `DATABASE_URL` | `hermes-router.db` |
| `--config <path>` | — | none |
| `--bind <addr>` | `BIND_ADDR` | `0.0.0.0` |
| `--port <port>` | `PORT` | `2017` |
| `--public-base-url <url>` | `HERMES_ROUTER_PUBLIC_BASE_URL` | empty |
| `--trusted-proxy <cidr>` | appends to the trusted proxy list | empty |

`migrate` initializes an empty database from the schema baseline or upgrades an
existing database to the current generation. It does not start the HTTP server.

## Config file

`--config` points to a JSON file with two optional keys:

```json
{
  "jwt_secret": "…",
  "channel_secret": "…"
}
```

Unknown keys are ignored. Environment variables take precedence over the file.

## Environment keys

| Key | Default | Purpose |
|---|---|---|
| `PORT` | `2017` | HTTP listen port |
| `BIND_ADDR` | `0.0.0.0` | HTTP listen address |
| `DATABASE_URL` | `hermes-router.db` | SQLite file path; a PostgreSQL DSN is recognized but the backend is not enabled in this build (startup fails explicitly, no silent SQLite fallback) |
| `STATIC_DIR` | empty | Filesystem WebUI override; empty uses the embedded build |
| `JWT_SECRET` | generated | JWT signing key (HS256, 32 bytes); persisted if empty |
| `JWT_SECRET_OLD` | empty | Previous JWT key accepted during rotation |
| `HERMES_ROUTER_CHANNEL_SECRET` | generated | Master key for credential/payment/mail ciphertexts |
| `HERMES_ROUTER_ENV` | `dev` | `dev` or `production`; production tightens cookies |
| `HERMES_ROUTER_DEPLOYMENT_ROLE` | `standalone` | `standalone`, `staging` or `test-replica` |
| `HERMES_ROUTER_TRUSTED_PROXIES` | empty | CIDRs allowed to supply forwarded client-IP headers |
| `HERMES_ROUTER_METRICS_TOKEN` | empty | Bearer token for remote `/metrics`; empty allows loopback only |
| `DB_MAX_CONNECTIONS` | `8` | SQLite pool upper bound |
| `HERMES_ROUTER_DB_BUSY_TIMEOUT_MS` | `10000` | Busy timeout while waiting for the single writer |
| `HERMES_ROUTER_PUBLIC_BASE_URL` | empty | Absolute public origin for OAuth redirects and payment notify URLs |
| `HERMES_ROUTER_LOG_FORMAT` | text | `json` for structured lines |
| `HERMES_ROUTER_LOG_MODE` | `both` with a log dir, else `stdout` | `stdout`, `file` or `both` |
| `HERMES_ROUTER_LOG_DIR` | empty | Daily rolling log directory; empty disables the file writer |
| `HERMES_ROUTER_LOG_RETAIN_DAYS` | `14` | Rotated log retention in days (1–90) |
| `HERMES_ROUTER_ARCHIVE_ENABLED` | `true` | Cold-archive settled call logs |
| `HERMES_ROUTER_ARCHIVE_DIR` | `<db dir>/archive` | Cold archive directory |
| `HERMES_ROUTER_ARCHIVE_CALL_LOGS_ROWS` | `1000000` | Hot call-log row budget (100000–20000000) |
| `HERMES_ROUTER_ARCHIVE_OUTBOX_ROWS` | `100000` | Hot terminal settlement-outbox budget (10000–20000000) |
| `HERMES_ROUTER_ARCHIVE_QUOTA_USAGE_ROWS` | `500000` | Hot quota-card usage budget (10000–20000000) |
| `HERMES_ROUTER_ARCHIVE_WALLET_TX_ROWS` | `1000000` | Wallet-transaction cold-backup trigger (10000–20000000; never deleted) |
| `HERMES_ROUTER_ARCHIVE_LEDGER_ROWS` | `2000000` | Ledger-entry cold-backup trigger (10000–20000000; never deleted) |
| `HERMES_ROUTER_ARCHIVE_LOW_WATER_PCT` | `50` | Release until this percentage remains (10–90; the settings row wins) |
| `HERMES_ROUTER_ARCHIVE_BATCH_ROWS` | `100000` | Rows exported per pass (10000–500000; the settings row wins) |

All archive budgets also exist as `system_settings` keys (same names with
underscores, e.g. `archive_call_logs_rows`) and can be changed at runtime via
`PATCH /admin/settings`; env values seed the defaults.
| `HERMES_ROUTER_GITHUB_API_BASE` | `https://api.github.com` | GitHub API base for Star gate checks (mock/Enterprise) |
| `HERMES_ROUTER_RETENTION_*_DAYS` | per table | TTL for marketing/audit/operational rows |
| `RUST_LOG` | `info` | Tracing filter |
| `HERMES_ROUTER_ALLOC_STATS` | unset | Any non-empty value emits an allocator/memory diagnostics line every 60s |
| `MIMALLOC_ALLOW_THP` | `0` in deployment assets | Disable transparent huge pages for this process (2 MB RSS accounting inflates idle private memory) |
| `MIMALLOC_PURGE_DELAY` | `0` in the root compose and `.env.example`; unset = mimalloc default | Eager purge delay in ms |

Retired keys such as `ADMIN_EMAIL` and `ADMIN_PASSWORD` are kept only as
tombstones; the first registered account becomes the administrator.

## Runtime settings

Most operational behavior is stored in `system_settings` and changed through the
admin API or console, not through environment variables. Examples: brand name,
compression switch, trusted proxy CIDRs after first boot, protocol switches,
request limits, mail templates and sync intervals.

Environment values marked as seeds are applied on first boot; the database
setting becomes the live source afterwards.

### Credential and upstream-model health

These keys are read through the gateway setting snapshot (hot reload after an
admin write):

| Key | Default | Range | Meaning |
|---|---:|---|---|
| `leg_cooldown_secs` | 60 | 0–3600 | Base cooling seconds; `0` disables the failure-memory mechanism |
| `resilience_backoff_growth` | `linear` | `linear` / `exponential` | Linear = N, 2N, 3N…; exponential = N, 2N, 4N… |
| `resilience_max_cooldowns` | 5 | 1–20 | Consecutive cooling episodes before the entity is disabled |
| `resilience_backoff_cap_secs` | 3600 | 60–86400 | Cooling upper bound |
| `resilience_failure_threshold` | 1 | 1–10 | Consecutive failures before cooling starts |
| `resilience_half_open_probes` | 1 | 1–10 | Concurrent probes allowed on a half-open endpoint/channel circuit |
| `resilience_error_rate_window_secs` | 60 | 0–3600 | Channel error-rate window; `0` disables it |
| `resilience_error_rate_min_samples` | 20 | 1–1000 | Minimum samples before the error-rate circuit can open |
| `resilience_error_rate_threshold_permille` | 650 | 1–1000 | Error-rate trip line |
| `upstream_attempt_cap` | 6 | 1–32 | Maximum attempts within one channel |
| `capacity_busy_ttl_secs` | 30 | 0–300 | Local busy-marker lifetime after an upstream capacity failure; `0` disables the marker. This is inferred locally, not an upstream-reported busy/idle state. |

`credential_cooldown_secs` in a provider instance's JSON config is a separate
**capacity-saturation** guard; it is not the credential failure cooldown.
Instance JSON keys `max_concurrency` and `max_concurrency_per_credential` are
read once per request into the routing snapshot and gate candidate selection
before ordering; `0` means unlimited.
Credential/model failure health lives in the database and is managed from the
console under the credential or instance-model health actions.

## Key files

These files live next to the database unless overridden:

| File | Contents |
|---|---|
| `hermes-router.secret` | Master key for AES-256-GCM ciphertexts (32 bytes, hex; mode 0600) |
| `hermes-router.jwt-secret` | JWT signing key |
| `hermes-router.installed` | Installation marker; makes first-boot initialization idempotent |
| `hermes-router.db.lock` | Single-instance lease |

Back up `hermes-router.secret` with the database. Restoring a database onto a
different instance without the same master key makes encrypted credentials
unreadable.

## Deployment role

- `standalone` — normal single-machine deployment.
- `staging` — test leg; shows the console staging badge and uses the staging
  role gate in `/ready`.
- `test-replica` — legacy alias.

An invalid role or an invalid public base URL fails at startup instead of
falling back silently.

## Logging

- `RUST_LOG` controls the tracing filter.
- `HERMES_ROUTER_LOG_FORMAT=json` emits one JSON object per line.
- `HERMES_ROUTER_LOG_MODE` selects the destination: `stdout` (terminal and
  `docker logs`), `file` (`HERMES_ROUTER_LOG_DIR` daily files) or `both`
  (default when a log directory is set).
- `HERMES_ROUTER_LOG_RETAIN_DAYS` controls rotated-file retention (default 14,
  range 1–90).
- Every HTTP response carries `x-request-id`; usage and admin decision views can
  be joined on it.

## Single-writer warning

SQLite runs in WAL mode: concurrent reads, serialized writes. A second process
or container pointing at the same database will hit `database is locked`. Run
one gateway per database. `busy_timeout` waits for the writer; it does not make
concurrent writers safe.
