-- 30 -> 31 repair segment: a drifted database (generation already stamped
-- but marketing objects missing or malformed, e.g. a hand-created `gifts`
-- table that made the main segment skip) is rebuilt to the baseline
-- objects. Every CREATE is IF NOT EXISTS with byte-identical DDL to
-- schema_baseline.sql generation 32 where the object does not exist yet;
-- existing-but-drifted objects are left to the parity check to reject
-- (fail-closed, never silently rewritten). New tables start empty.

PRAGMA foreign_keys = OFF;

-- table gifts
-- PROMOTION_V1(2026-12-13 业主令①②③):礼品 = 可发放物,kind 与载荷解耦;
-- balance/tokens/subscription 三形态,领取方经 gift_issues 统一发放。
CREATE TABLE IF NOT EXISTS gifts (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    code          TEXT NOT NULL COLLATE NOCASE,
    kind          TEXT NOT NULL CHECK (kind IN ('balance', 'tokens', 'subscription')),
    title         TEXT NOT NULL DEFAULT '',
    description   TEXT NOT NULL DEFAULT '',
    amount_micros INTEGER CHECK (amount_micros IS NULL OR amount_micros > 0),
    tokens        INTEGER CHECK (tokens IS NULL OR tokens > 0),
    plan_code     TEXT,
    valid_days    INTEGER NOT NULL DEFAULT 30 CHECK (valid_days >= 0),
    is_enabled    INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    CHECK (
        (kind = 'balance' AND amount_micros IS NOT NULL AND tokens IS NULL AND plan_code IS NULL)
        OR (kind = 'tokens' AND tokens IS NOT NULL AND amount_micros IS NULL AND plan_code IS NULL)
        OR (kind = 'subscription' AND plan_code IS NOT NULL AND amount_micros IS NULL AND tokens IS NULL)
    )
);
-- table gift_models
CREATE TABLE IF NOT EXISTS gift_models (
    gift_id          INTEGER NOT NULL REFERENCES gifts(id) ON DELETE CASCADE,
    virtual_model_id INTEGER NOT NULL,
    PRIMARY KEY (gift_id, virtual_model_id)
);
-- table tasks
-- 原 reward_gates 归位:任务 = 可验证条件(kind + params),由活动引用。
CREATE TABLE IF NOT EXISTS tasks (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code        TEXT NOT NULL COLLATE NOCASE,
    task_kind   TEXT NOT NULL,
    params      TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(params)),
    title       TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    is_enabled  INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    deleted_at  INTEGER,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
-- table activities
-- 活动 = 多任务 + 多礼品 + 时间窗 + 频次/弹窗。
CREATE TABLE IF NOT EXISTS activities (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    code           TEXT NOT NULL COLLATE NOCASE,
    title          TEXT NOT NULL,
    description    TEXT NOT NULL DEFAULT '',
    starts_at      INTEGER,
    ends_at        INTEGER,
    daily_limit    INTEGER CHECK (daily_limit IS NULL OR daily_limit >= 0),
    per_user_limit INTEGER CHECK (per_user_limit IS NULL OR per_user_limit >= 0),
    total_limit    INTEGER CHECK (total_limit IS NULL OR total_limit >= 0),
    popup          INTEGER NOT NULL DEFAULT 0 CHECK (popup IN (0, 1)),
    is_enabled     INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    deleted_at     INTEGER,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL,
    CHECK (ends_at IS NULL OR starts_at IS NULL OR ends_at >= starts_at)
);
-- table activity_tasks
CREATE TABLE IF NOT EXISTS activity_tasks (
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE CASCADE,
    task_id     INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    PRIMARY KEY (activity_id, task_id)
);
-- table activity_gifts
CREATE TABLE IF NOT EXISTS activity_gifts (
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE CASCADE,
    gift_id     INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    PRIMARY KEY (activity_id, gift_id)
);
-- table activity_claims
CREATE TABLE IF NOT EXISTS activity_claims (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    claim_uid   TEXT NOT NULL UNIQUE,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE RESTRICT,
    evidence    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(evidence)),
    claimed_at  INTEGER NOT NULL
);
-- table gift_code_batches
CREATE TABLE IF NOT EXISTS gift_code_batches (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_uid  TEXT NOT NULL UNIQUE,
    title      TEXT NOT NULL DEFAULT '',
    memo       TEXT NOT NULL DEFAULT '',
    quantity   INTEGER NOT NULL CHECK (quantity > 0),
    expires_at INTEGER,
    is_active  INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL
);
-- table gift_codes
CREATE TABLE IF NOT EXISTS gift_codes (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id    INTEGER NOT NULL REFERENCES gift_code_batches(id) ON DELETE CASCADE,
    code_hash   TEXT NOT NULL UNIQUE,
    code_cipher BLOB,
    code_hint   TEXT NOT NULL DEFAULT '',
    max_uses    INTEGER NOT NULL DEFAULT 1 CHECK (max_uses >= 1),
    expires_at  INTEGER,
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at  INTEGER NOT NULL
);
-- table gift_code_batch_gifts
CREATE TABLE IF NOT EXISTS gift_code_batch_gifts (
    batch_id INTEGER NOT NULL REFERENCES gift_code_batches(id) ON DELETE CASCADE,
    gift_id  INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    PRIMARY KEY (batch_id, gift_id)
);
-- table gift_code_claims
CREATE TABLE IF NOT EXISTS gift_code_claims (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code_id     INTEGER NOT NULL REFERENCES gift_codes(id) ON DELETE CASCADE,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    redeemed_at INTEGER NOT NULL,
    UNIQUE (code_id, user_id)
);
-- table gift_issues
CREATE TABLE IF NOT EXISTS gift_issues (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    gift_id           INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    user_id           TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    activity_claim_id INTEGER REFERENCES activity_claims(id) ON DELETE CASCADE,
    code_claim_id     INTEGER REFERENCES gift_code_claims(id) ON DELETE CASCADE,
    status            TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'issued', 'failed')),
    issued_ref        TEXT,
    error             TEXT NOT NULL DEFAULT '',
    created_at        INTEGER NOT NULL,
    issued_at         INTEGER,
    CHECK ((activity_claim_id IS NOT NULL) <> (code_claim_id IS NOT NULL)),
    UNIQUE (activity_claim_id, gift_id),
    UNIQUE (code_claim_id, gift_id)
);
-- table quota_cards
CREATE TABLE IF NOT EXISTS quota_cards (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    card_uid      TEXT NOT NULL UNIQUE,
    user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    gift_id       INTEGER REFERENCES gifts(id) ON DELETE SET NULL,
    claim_id      INTEGER REFERENCES activity_claims(id) ON DELETE SET NULL,
    title         TEXT NOT NULL DEFAULT '',
    tokens_total  INTEGER NOT NULL CHECK (tokens_total > 0),
    tokens_used   INTEGER NOT NULL DEFAULT 0 CHECK (tokens_used >= 0 AND tokens_used <= tokens_total),
    valid_from    INTEGER NOT NULL,
    expires_at    INTEGER,
    revoked_at    INTEGER,
    created_at    INTEGER NOT NULL,
    CHECK (expires_at IS NULL OR expires_at >= valid_from)
);

CREATE INDEX IF NOT EXISTS idx_quota_cards_user ON quota_cards(user_id, expires_at, id);
CREATE INDEX IF NOT EXISTS idx_gifts_live ON gifts(is_enabled, deleted_at);
CREATE UNIQUE INDEX IF NOT EXISTS ux_gifts_code ON gifts(code) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_gift_models_model ON gift_models(virtual_model_id, gift_id);
CREATE INDEX IF NOT EXISTS idx_tasks_live ON tasks(is_enabled, deleted_at);
CREATE UNIQUE INDEX IF NOT EXISTS ux_tasks_code ON tasks(code) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_activities_live ON activities(is_enabled, deleted_at, popup);
CREATE UNIQUE INDEX IF NOT EXISTS ux_activities_code ON activities(code) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_activity_gifts_gift ON activity_gifts(gift_id);
CREATE INDEX IF NOT EXISTS idx_activity_tasks_task ON activity_tasks(task_id);
CREATE INDEX IF NOT EXISTS idx_activity_claims_activity ON activity_claims(activity_id, claimed_at);
CREATE INDEX IF NOT EXISTS idx_activity_claims_user_activity ON activity_claims(user_id, activity_id, claimed_at);
CREATE INDEX IF NOT EXISTS idx_activity_claims_user ON activity_claims(user_id, claimed_at);
CREATE INDEX IF NOT EXISTS idx_gift_code_batch_gifts_gift ON gift_code_batch_gifts(gift_id);
CREATE INDEX IF NOT EXISTS idx_gift_codes_batch ON gift_codes(batch_id);
CREATE INDEX IF NOT EXISTS idx_gift_codes_status ON gift_codes(is_active, expires_at);
CREATE INDEX IF NOT EXISTS idx_gift_code_claims_code ON gift_code_claims(code_id);
CREATE INDEX IF NOT EXISTS idx_gift_code_claims_user ON gift_code_claims(user_id, redeemed_at);
CREATE INDEX IF NOT EXISTS idx_gift_issues_status ON gift_issues(status, created_at);
CREATE INDEX IF NOT EXISTS idx_gift_issues_user ON gift_issues(user_id, created_at);

PRAGMA foreign_key_check;
