# Configuration

The server reads configuration from CLI arguments, environment variables and an
optional JSON config file. Precedence is:

**CLI arguments > environment variables > config file > defaults.**

.env.example documents the regular runtime keys with their defaults. A missing
database is not initialized by the server: run `hermes-router migrate` explicitly
first. Missing JWT/master keys are generated and persisted automatically.

## CLI

```
hermes-router [OPTIONS]
hermes-router migrate [--dry-run|--status] [OPTIONS]
hermes-router restore [OPTIONS]
hermes-router retention [OPTIONS]
```

| Flag | Overrides | Default |
|---|---|---|
| `--db <path>` | `DATABASE_URL` | `hermes-router.db` |
| `--config <path>` | — | none |
| `--bind <addr>` | `BIND_ADDR` | `0.0.0.0` |
| `--port <port>` | `PORT` | `2017` |
| `--public-base-url <url>` | `HERMES_ROUTER_PUBLIC_BASE_URL` | empty |
| `--console-base-url <url>` | `HERMES_ROUTER_CONSOLE_BASE_URL` | empty |
| — | `HERMES_ROUTER_CORS_ALLOWED_ORIGINS` | empty |
| — | `HERMES_ROUTER_WEBUI_ENABLED` | `true` |
| `--trusted-proxy <cidr>` | appends to the trusted proxy list | empty |

`migrate` initializes an empty database from the schema baseline or upgrades an
existing database along the upgrade chain (35→36→37→38) to the current generation.
`restore`
applies an uploaded pending restore while the server is stopped. `retention`
runs one explicit retention pass for an external scheduler. None of them starts
the HTTP server.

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
| `DB_MAX_CONNECTIONS` | `8` | SQLite connection pool upper bound (WAL readers; writes serialize) |
| `HERMES_ROUTER_DB_BUSY_TIMEOUT_MS` | `10000` | Busy timeout in ms while waiting for the single writer |
| `HERMES_ROUTER_PUBLIC_BASE_URL` | empty | Absolute public origin for OAuth redirects and payment notify URLs |
| `HERMES_ROUTER_LOG_FORMAT` | text | `json` for structured lines |
| `HERMES_ROUTER_LOG_MODE` | `both` with a log dir, else `stdout` | `stdout`, `file` or `both` |
| `HERMES_ROUTER_LOG_DIR` | empty | Daily rolling log directory; empty disables the file writer |
| `HERMES_ROUTER_LOG_RETAIN_DAYS` | `14` | Rotated log retention in days (1–90); expired files are pruned at startup |
| `HERMES_ROUTER_ARCHIVE_ENABLED` | `true` | Cold-archive settled call logs |
| `HERMES_ROUTER_ARCHIVE_DIR` | `<db dir>/archive` | Cold archive directory |
| `HERMES_ROUTER_ARCHIVE_CALL_LOGS_ROWS` | `1000000` | Hot call-log row budget (100000–20000000) |
| `HERMES_ROUTER_ARCHIVE_QUOTA_USAGE_ROWS` | `500000` | Hot quota-card usage budget (10000–20000000) |
| `HERMES_ROUTER_ARCHIVE_WALLET_TX_ROWS` | `1000000` | Wallet-transaction cold-backup trigger (10000–20000000; never deleted) |
| `HERMES_ROUTER_ARCHIVE_LOW_WATER_PCT` | `50` | Release until this percentage remains (10–90; the settings row wins) |
| `HERMES_ROUTER_ARCHIVE_BATCH_ROWS` | `100000` | Rows exported per pass (10000–500000; the settings row wins) |

All archive budgets also exist as `system_settings` keys (same names with
underscores, e.g. `archive_call_logs_rows`) and can be changed at runtime via
`PATCH /admin/settings`; env values seed the defaults.
| `HERMES_ROUTER_GITHUB_API_BASE` | `https://api.github.com` | GitHub API base for Star gate checks (mock/Enterprise) |
| `HERMES_ROUTER_RETENTION_*_DAYS` | per table | TTL for marketing/audit/operational rows |
| `RUST_LOG` | `info` | Tracing filter |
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

### Credential and upstream-model policy

Credential availability is the durable `enabled` switch on the credential row.
Failure classification, failover, attempt budgets and capacity permits are
per-request; classified failures feed bounded process-local cooldown state,
with no persisted health table. The hold settings control request-scoped
in-memory reservations (no database hold rows or background reclamation).

### Security fence (illegal content only, off by default)

Administrators manage the complete public fence policy from the console
**Security fence** page (`/console/security-fence`) or
`GET/PUT /api/v1/admin/security-fence`. The policy contains:

- `security_fence_enabled` — global master switch, **default `false`**;
- three rule-group switches — `malware_creation`, `fraud_abuse`,
  `prohibited_material` (default `true`);
- `security_fence_defensive_exempt` — defensive/security-research context
  exemption (default `true`);
- `security_fence_rules` — editable rule list (`id`, `group`, `pattern`,
  `enabled`), seeded with factory rules as data;
- `security_fence_template_zh` / `security_fence_template_en` — editable refusal
  templates.

Writes validate rule IDs, regex patterns and template bounds, persist in
settings and hot-reload the gateway snapshot; invalid configuration returns
`400 invalid_security_fence_config` without changing the active policy. Group
switches only take effect while the master switch is on. Every provider
instance additionally accepts reserved `config.security_fence` (boolean,
**default off**); a model is scanned only when at least one candidate instance
explicitly opts in. Hits return a protocol-native refusal response (no hint
text) without an upstream call or billing; invalid stored policy fails closed.
Credentials, personal data and internal/confidential project handling are not
part of the public fence; those are handled by provider-specific drivers (Pirten
redaction). See [DRIVERS.md](DRIVERS.md) and the core `FENCE.md`.

### Provider egress proxy

A provider instance may route its upstream traffic through an egress proxy. The
proxy is accepted as `config.proxy_url` on create/update but never stored in
`config`: it is sealed into `provider_instances.proxy_url_cipher` (associated
data bound to the row id) and exposed only as `proxy_url_hint`
(`scheme://host:port`) plus `has_proxy_url`.
`GET /api/v1/admin/provider-instances/{id}/proxy-url/reveal` returns the
plaintext and records an admin audit event. The driver must declare
`egress_proxy_allowed` (see `docs/DRIVERS.md`) or the write is rejected.

| Value | Behaviour |
|---|---|
| `http://`, `https://`, `socks5://`, `socks5h://` | Passed through to the driver HTTP stack |
| `vless://uuid@host:port?...` | Terminated in-process by a loopback SOCKS5 bridge; drivers and HTTP clients need no change |

VLESS links accept `security=none|tls|reality`, `type=tcp|raw|ws`, `sni`,
`allowInsecure=1` and, for WebSocket, `path` and `host`. REALITY requires `pbk`
(optionally `sid`); its ClientHello carries an `X25519MLKEM768` hybrid key share
(matching current Xray-core / sing-box servers). `pqv` is rejected because the
ML-DSA-65 certificate extension is not implemented. `flow=xtls-rprx-vision` (including the `-udp443`
spelling) is carried only with `security=tls` (negotiated TLS 1.3) or
`security=reality` on RAW/TCP: it implements the Vision padding frames and the
TLS 1.3 splice (`Direct`) switch. Anything outside this set fails closed with
`proxy_misconfigured` (bad link or proxy) or `proxy_unsupported` (known but not
carried) instead of silently connecting directly. The loopback bridge, its
per-process credentials and its tunnel limit start lazily on first use and never
spawn background workers.

## Key files

These files live next to the database unless overridden:

| File | Contents |
|---|---|
| `hermes-router.secret` | Master key for AES-256-GCM ciphertexts (32 bytes, hex; mode 0600) |
| `hermes-router.jwt-secret` | JWT signing key |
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
  range 1–90); expired files are pruned when the process starts.
- Every HTTP response carries `x-request-id`; usage and admin decision views can
  be joined on it.

## Single-writer warning

SQLite runs in WAL mode: concurrent reads, serialized writes. A second process
or container pointing at the same database will hit `database is locked`. Run
one gateway per database. `busy_timeout` waits for the writer; it does not make
concurrent writers safe.
