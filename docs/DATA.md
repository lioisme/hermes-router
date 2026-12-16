# Data lifecycle

The gateway keeps one SQLite database plus cold archive files. Every table
belongs to exactly one of three lifecycle classes.

## 1. Long-lived

Never deleted by maintenance:

- users, OAuth identities, invite relations, API keys
- credentials, channels, provider instances, model catalog
- wallets, ledger accounts/balances, top-ups, withdrawals, disputes
- system settings and announcements that have not expired

Back these up with the database and the master key. They are state, not cache.

## 2. Count-archived

`call_logs` and `call_matches` are bounded by hot row count, not by time:

Per-table budgets live in `system_settings` (runtime-editable via
`PATCH /admin/settings`; the environment variables below only seed / override
when no row exists):

| Table | Setting key | Default hot rows | On pass |
|---|---|---:|---|
| `call_logs` + `call_matches` | `archive_call_logs_rows` | 1,000,000 | export, verify, delete |
| `settlement_outbox` (terminal rows) | `archive_outbox_rows` | 100,000 | export, verify, delete |
| `quota_card_usage` | `archive_quota_usage_rows` | 500,000 | export, verify, delete |
| `wallet_transactions` | `archive_wallet_tx_rows` | 1,000,000 | export + watermark only |
| `ledger_entries` | `archive_ledger_rows` | 2,000,000 | export + watermark only |

Shared knobs: `archive_low_water_pct` (default 50, 10–90) and
`archive_batch_rows` (default 100,000, 5,000–500,000; the environment override
is clamped to 10,000–500,000). `wallet_transactions`
and the ledger are append-only at the database boundary (`wallet_tx_no_delete`
applies while the user row exists, `trg_ledger_*_no_delete` always) — they are
cold-backed up, never deleted from the hot database.

| Variable | Default | Range |
|---|---:|---:|
| `HERMES_ROUTER_ARCHIVE_CALL_LOGS_ROWS` | 1,000,000 | 100,000–20,000,000 |
| `HERMES_ROUTER_ARCHIVE_OUTBOX_ROWS` | 100,000 | 10,000–20,000,000 |
| `HERMES_ROUTER_ARCHIVE_QUOTA_USAGE_ROWS` | 500,000 | 10,000–20,000,000 |
| `HERMES_ROUTER_ARCHIVE_WALLET_TX_ROWS` | 1,000,000 | 10,000–20,000,000 |
| `HERMES_ROUTER_ARCHIVE_LEDGER_ROWS` | 2,000,000 | 10,000–20,000,000 |
| `HERMES_ROUTER_ARCHIVE_LOW_WATER_PCT` | 50 | 10–90 |
| `HERMES_ROUTER_ARCHIVE_BATCH_ROWS` | 100,000 | 10,000–500,000 |

When the **pending row count** (eligible rows for deletable tables; rows above
the archive watermark for export-only tables) exceeds the budget, the oldest
rows are exported and — for deletable tables — deleted until the low-water
mark. The trigger is a row count, never `COUNT(*) - max_id`. Each pass handles
at most one batch; a large backlog drains over several hourly passes. Both the
automatic worker and `POST /admin/archive/run` read the same `system_settings`
values; the environment variables only seed a missing row.

Cold files are streamed NDJSON (`*.ndjson.gz`, one JSON object per line) under
`HERMES_ROUTER_ARCHIVE_DIR` (default `<database dir>/archive/<table>/`).
`call_logs` passes also write the paired `call_matches` file and record its path
in `archive_runs.companion_path`. `archive_runs` records the file, id range, row
count, SHA-256 checksum and status (`verified`, `done`, `failed`); `archive_state`
records the hot watermark. Operators manage archives from **Console → Settings →
Data** or via:

| Endpoint | Purpose |
|---|---|
| `GET /admin/archive` | thresholds, hot counts, watermarks, latest runs |
| `GET /admin/archive/runs?page&page_size&table&status` | paged file manifest (file presence, checksum, bytes) |
| `GET /admin/archive/runs/{id}/download[?part=companion]` | download a cold file (path must stay under the archive root) |
| `POST /admin/archive/runs/batch` `{ids, op:"delete"}` | delete cold files and run rows (watermarks untouched) |
| `POST /admin/archive/run` | trigger one bounded pass now |

Deleting an archive file is irreversible; it is not a rollback source. Read cold
files with:

```bash
zcat /data/archive/call_logs/call_logs-*.ndjson.gz | jq -c 'select(.user_id=="u_…")'
```

Hourly rollups (`usage_rollup_*`, `usage_call_rollup_*`) are **never** deleted
by archiving. Main rollups are maintained by SQL triggers in the same
transaction as each fact row; dimension rollups are written in that same
transaction and roll back with it on failure. Dashboards therefore keep
historical totals without any rebuild or integrity patrol. Archive files are not
regenerable from the hot database — back them up with the database.

## 3. TTL-released

The hourly `data_retention` task deletes rows older than a configurable window.
Each variable is clamped; the default is shown.

| Variable | Default | Range | Data |
|---|---:|---:|---|
| `HERMES_ROUTER_RETENTION_AUTH_EVENTS_DAYS` | 180 | 30–730 | login/register/security timeline |
| `HERMES_ROUTER_RETENTION_ADMIN_EVENTS_DAYS` | 365 | 30–1825 | admin mutation audit |
| `HERMES_ROUTER_RETENTION_ROUTING_DECISIONS_DAYS` | 30 | 7–180 | per-request routing decisions |
| `HERMES_ROUTER_RETENTION_DEBUG_CAPTURES_DAYS` | 7 | 1–30 | captured request/response bodies |
| `HERMES_ROUTER_RETENTION_ANNOUNCEMENTS_DAYS` | 30 | 7–365 | expired announcements |
| `HERMES_ROUTER_RETENTION_ANNOUNCEMENT_READS_DAYS` | 90 | 7–365 | read receipts |
| `HERMES_ROUTER_RETENTION_EMAIL_VERIFICATIONS_DAYS` | 7 | 1–30 | expired email codes |
| `HERMES_ROUTER_RETENTION_INVITE_CODES_DAYS` | 90 | 7–730 | expired invite codes |
| `HERMES_ROUTER_RETENTION_QUOTA_CARDS_DAYS` | 30 | 7–365 | expired quota cards (usage cascades) |
| `HERMES_ROUTER_RETENTION_VIDEO_TASKS_DAYS` | 30 | 7–365 | expired video tasks |
| `HERMES_ROUTER_RETENTION_WALLET_HOLDS_DAYS` | 30 | 7–365 | settled/expired holds |
| `HERMES_ROUTER_RETENTION_PAYMENT_ATTEMPTS_DAYS` | 30 | 7–365 | payment callback attempts |

Deletion is batched (50,000 rows) so the single SQLite writer is not held for
long. Setting a window shorter than the default is allowed down to the minimum;
values above the maximum are clamped, never rejected at runtime.

## Practical guidance

- Back up `hermes-router.db`, `hermes-router.secret`, `hermes-router.jwt-secret`
  **and** `HERMES_ROUTER_ARCHIVE_DIR`.
- Archiving is disabled with `HERMES_ROUTER_ARCHIVE_ENABLED=false`; the hot table
  then grows without bound. Use only for short-lived test instances.
- The archive is a cold record, not an online rollback source. Restoring calls
  means importing the NDJSON into a separate database.
