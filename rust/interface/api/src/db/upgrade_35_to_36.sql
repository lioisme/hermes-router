-- 35 -> 36: remove consistency/compensation storage.
--
-- * wallet_holds / settlement_outbox: funding and settlement now commit in the
--   same request transaction as the immutable call fact.
-- * ledger_accounts / ledger_balances / ledger_entries / ledger_transactions:
--   one balance row (wallets) plus one immutable wallet_transactions entry is the
--   single money source; no double-entry mirror or parity patrol.
-- * disputes now references the wallet entry directly.
-- * missing business anchors become database constraints.
--
-- Shape-gated by the presence of ledger_accounts in db_init.rs.
PRAGMA foreign_keys = OFF;

DROP TRIGGER IF EXISTS trg_ledger_entries_no_delete;
DROP TRIGGER IF EXISTS trg_ledger_entries_no_update;
DROP TRIGGER IF EXISTS trg_ledger_tx_no_delete;
DROP TRIGGER IF EXISTS trg_ledger_tx_no_update;
DROP TRIGGER IF EXISTS trg_call_logs_rollup_finalize;
DROP TRIGGER IF EXISTS trg_call_logs_call_rollup_finalize;
DROP TRIGGER IF EXISTS trg_call_logs_settlement_projection_guard;

DROP TABLE IF EXISTS ledger_entries;
DROP TABLE IF EXISTS ledger_balances;
DROP TABLE IF EXISTS ledger_transactions;
DROP TABLE IF EXISTS ledger_accounts;
DROP TABLE IF EXISTS settlement_outbox;
DROP TABLE IF EXISTS wallet_holds;
DROP TABLE IF EXISTS provider_credential_health;
DROP TABLE IF EXISTS virtual_model_route_health;
DROP TABLE IF EXISTS schema_migrations;

CREATE TABLE disputes_v36 (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    dispute_no        TEXT NOT NULL UNIQUE,
    consumer_user_id  TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    txn_id            INTEGER NOT NULL REFERENCES wallet_transactions(id) ON DELETE RESTRICT,
    amount_micros     INTEGER NOT NULL CHECK (amount_micros > 0),
    status            TEXT NOT NULL CHECK (status IN ('open','investigating','refunded','rejected','closed')),
    reason            TEXT NOT NULL DEFAULT '',
    resolution        TEXT NOT NULL DEFAULT '',
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);
INSERT INTO disputes_v36
    (id, dispute_no, consumer_user_id, txn_id, amount_micros, status, reason, resolution, created_at, updated_at)
SELECT id, dispute_no, consumer_user_id, txn_id, amount_micros, status, reason, resolution, created_at, updated_at
FROM disputes;
DROP TABLE disputes;
ALTER TABLE disputes_v36 RENAME TO disputes;

-- 历史 redeem 流水以礼品码/礼品数字 ID 作为 ref_id，多用户共享同一码时会重复；
-- 新发放单锚使用 `gift:{issue_id}`（见 wallet.rs::grant_gift_tx）。唯一约束只覆盖
-- 新格式，保留历史 append-only 行不改写。
DROP INDEX IF EXISTS idx_wallet_tx_redeem_ref;
CREATE UNIQUE INDEX idx_wallet_tx_redeem_ref
    ON wallet_transactions(ref_id)
    WHERE kind = 'redeem' AND ref_id IS NOT NULL AND ref_id LIKE 'gift:%';
CREATE UNIQUE INDEX IF NOT EXISTS idx_wallet_tx_topup_ref
    ON wallet_transactions(ref_id) WHERE kind = 'topup' AND ref_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS ux_receivables_ref_kind
    ON platform_receivables(ref_kind, ref_id);

DELETE FROM system_settings WHERE key IN ('archive_ledger_rows', 'archive_outbox_rows');
