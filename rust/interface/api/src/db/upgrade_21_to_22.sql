-- CALL_LEDGER_DECOUPLE_V1 · schema generation 21 → 22.
-- One-shot manual migration: run `hermes-router migrate` against the existing
-- database. The statements below are idempotent for a single re-run of the
-- migrator and fail closed on any unexpected v21 shape.
PRAGMA foreign_keys = OFF;
BEGIN;

-- 1. Activate the settlement outbox. Rebuild the table so the sqlite_master
--    DDL matches the generation-22 baseline byte for byte (ALTER ADD COLUMN
--    would append text and fail the schema parity gate).
ALTER TABLE settlement_outbox RENAME TO settlement_outbox_v21;
CREATE TABLE settlement_outbox (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id        TEXT NOT NULL UNIQUE,
    event_type      TEXT NOT NULL,
    payload         TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','processing','done','dead')),
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL,
    last_error      TEXT,
    subject_user_id TEXT NOT NULL DEFAULT '',
    amount_micros   INTEGER NOT NULL DEFAULT 0 CHECK (amount_micros >= 0),
    projected_at    INTEGER,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);
INSERT INTO settlement_outbox
    (id, event_id, event_type, payload, status, attempts, next_attempt_at, last_error, created_at, updated_at)
    SELECT id, event_id, event_type, payload, status, attempts, next_attempt_at, last_error, created_at, updated_at
    FROM settlement_outbox_v21;
DROP TABLE settlement_outbox_v21;
CREATE INDEX ix_settlement_outbox_due
    ON settlement_outbox(status, next_attempt_at);
CREATE INDEX ix_settlement_outbox_user
    ON settlement_outbox(subject_user_id, status);

-- 2. Widen the auth-event vocabulary. SQLite cannot alter a CHECK constraint,
--    so the table is rebuilt; every existing row is preserved.
ALTER TABLE auth_events RENAME TO auth_events_v21;
CREATE TABLE "auth_events" (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    TEXT REFERENCES users(id) ON DELETE SET NULL,
    username   TEXT NOT NULL DEFAULT '',
    event      TEXT NOT NULL CHECK (event IN
        ('register','login','login_failed','oauth_login','oauth_signup',
         'oauth_linked','oauth_unlinked',
         'password_changed','password_reset_requested','password_reset_completed',
         'email_changed','email_verified','username_changed',
         'api_key_created','api_key_updated','api_key_revoked','api_key_revealed',
         'session_revoked','invite_redeemed')),
    ip         TEXT NOT NULL DEFAULT '',
    user_agent TEXT NOT NULL DEFAULT '',
    detail     TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);
INSERT INTO auth_events (id, user_id, username, event, ip, user_agent, detail, created_at)
    SELECT id, user_id, username, event, ip, user_agent, detail, created_at FROM auth_events_v21;
DROP TABLE auth_events_v21;
CREATE INDEX idx_auth_events_user ON auth_events(user_id, id DESC);
CREATE INDEX idx_auth_events_created ON auth_events(created_at);

-- 3. Async settlement projection: settlement fields may be written once while
--    the row is still `unsettled`, then stay immutable. Recreate the terminal
--    guard without the three projection columns.
DROP TRIGGER IF EXISTS trg_call_logs_settlement_ref_frozen;
DROP TRIGGER IF EXISTS trg_call_logs_terminal_frozen;
CREATE TRIGGER trg_call_logs_settlement_projection_guard BEFORE UPDATE ON call_logs
WHEN OLD.status IS NOT NULL AND OLD.settlement_status <> 'unsettled' AND (
    NEW.settlement_status IS NOT OLD.settlement_status
    OR NEW.settlement_ref IS NOT OLD.settlement_ref
    OR NEW.payer_kind IS NOT OLD.payer_kind
    OR NEW.payee_kind IS NOT OLD.payee_kind
)
BEGIN
    SELECT RAISE(ABORT, 'settlement projection is write-once after unsettled');
END;
CREATE TRIGGER trg_call_logs_terminal_frozen BEFORE UPDATE ON call_logs
WHEN OLD.status IS NOT NULL AND (
    NEW.phase IS NOT OLD.phase OR NEW.status IS NOT OLD.status
    OR NEW.finished_at IS NOT OLD.finished_at OR NEW.created_at IS NOT OLD.created_at
    OR NEW.credential_ownership IS NOT OLD.credential_ownership
    OR NEW.prompt_tokens IS NOT OLD.prompt_tokens OR NEW.completion_tokens IS NOT OLD.completion_tokens
    OR NEW.total_tokens IS NOT OLD.total_tokens OR NEW.cached_tokens IS NOT OLD.cached_tokens
    OR NEW.cache_write_tokens IS NOT OLD.cache_write_tokens OR NEW.cache_write_1h_tokens IS NOT OLD.cache_write_1h_tokens
    OR NEW.reasoning_tokens IS NOT OLD.reasoning_tokens OR NEW.usage_estimated IS NOT OLD.usage_estimated
    OR NEW.list_micros IS NOT OLD.list_micros OR NEW.multiplier_ppm IS NOT OLD.multiplier_ppm
    OR NEW.quote_micros IS NOT OLD.quote_micros OR NEW.billing_mode IS NOT OLD.billing_mode
    OR NEW.rate_input_micros IS NOT OLD.rate_input_micros OR NEW.rate_output_micros IS NOT OLD.rate_output_micros
    OR NEW.rate_cache_read_micros IS NOT OLD.rate_cache_read_micros OR NEW.rate_cache_write_micros IS NOT OLD.rate_cache_write_micros
    OR NEW.price_version_id IS NOT OLD.price_version_id OR NEW.conversion_json IS NOT OLD.conversion_json
    OR NEW.latency_ms IS NOT OLD.latency_ms OR NEW.ttft_ms IS NOT OLD.ttft_ms OR NEW.duration_ms IS NOT OLD.duration_ms
    OR NEW.error_source IS NOT OLD.error_source OR NEW.error_code IS NOT OLD.error_code
    OR NEW.error_message IS NOT OLD.error_message OR NEW.upstream_status IS NOT OLD.upstream_status
    OR NEW.http_status IS NOT OLD.http_status OR NEW.upstream_detail IS NOT OLD.upstream_detail
    OR NEW.request_path IS NOT OLD.request_path OR NEW.client_ip IS NOT OLD.client_ip
    OR NEW.user_agent IS NOT OLD.user_agent OR NEW.upstream_request_id IS NOT OLD.upstream_request_id
    OR NEW.stream IS NOT OLD.stream OR NEW.reasoning_effort IS NOT OLD.reasoning_effort
    OR (NEW.user_id IS NOT OLD.user_id AND NEW.user_id IS NOT NULL)
    OR (NEW.api_key_id IS NOT OLD.api_key_id AND NEW.api_key_id IS NOT NULL)
    OR (NEW.virtual_model_id IS NOT OLD.virtual_model_id AND NEW.virtual_model_id IS NOT NULL)
    OR (NEW.physical_model_id IS NOT OLD.physical_model_id AND NEW.physical_model_id IS NOT NULL)
    OR (NEW.channel_id IS NOT OLD.channel_id AND NEW.channel_id IS NOT NULL)
    OR (NEW.credential_id IS NOT OLD.credential_id AND NEW.credential_id IS NOT NULL)
    OR (NEW.endpoint_id IS NOT OLD.endpoint_id AND NEW.endpoint_id IS NOT NULL)
    OR (NEW.caller_user_id IS NOT OLD.caller_user_id AND NEW.caller_user_id IS NOT NULL)
    OR (NEW.caller_api_key_id IS NOT OLD.caller_api_key_id AND NEW.caller_api_key_id IS NOT NULL)
    OR (NULLIF(OLD.vm_name_snapshot, '') IS NOT NULL AND NEW.vm_name_snapshot IS NOT OLD.vm_name_snapshot)
    OR (NULLIF(OLD.pm_name_snapshot, '') IS NOT NULL AND NEW.pm_name_snapshot IS NOT OLD.pm_name_snapshot)
    OR (NULLIF(OLD.channel_slug_snapshot, '') IS NOT NULL AND NEW.channel_slug_snapshot IS NOT OLD.channel_slug_snapshot)
    OR (NULLIF(OLD.credential_label_snapshot, '') IS NOT NULL AND NEW.credential_label_snapshot IS NOT OLD.credential_label_snapshot)
)
BEGIN
    SELECT RAISE(ABORT, 'terminal call facts are immutable');
END;

-- 4. Hygiene: test-only table and the retired pre-auth hold table.
DROP TABLE IF EXISTS _va3001_assert_invite_single_form;
DROP INDEX IF EXISTS ix_ledger_holds_account;
DROP INDEX IF EXISTS ux_ledger_holds_ref;
DROP TABLE IF EXISTS ledger_holds;

COMMIT;
