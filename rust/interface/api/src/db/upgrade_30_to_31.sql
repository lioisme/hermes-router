-- 30 -> 31: merge rewards/gates/tasks/drops and redeem codes into the
-- promotion model: gifts, tasks, activities, gift code batches.
--
-- Old tables are rebuilt or dropped; every new object below is byte-identical
-- to schema_baseline.sql generation 32 (schema_object_set parity).

PRAGMA foreign_keys = OFF;

-- The card table is rebuilt (item_id -> gift_id, user FK, claim FK target).
CREATE TABLE _quota_cards_old AS SELECT * FROM quota_cards;
DROP TABLE quota_cards;

-- table gifts
-- PROMOTION_V1(2026-12-13 业主令①②③):礼品 = 可发放物,kind 与载荷解耦;
-- balance/tokens/subscription 三形态,领取方经 gift_issues 统一发放。
CREATE TABLE gifts (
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
CREATE TABLE gift_models (
    gift_id          INTEGER NOT NULL REFERENCES gifts(id) ON DELETE CASCADE,
    virtual_model_id INTEGER NOT NULL,
    PRIMARY KEY (gift_id, virtual_model_id)
);
-- table tasks
-- 原 reward_gates 归位:任务 = 可验证条件(kind + params),由活动引用。
CREATE TABLE tasks (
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
-- 活动 = 多任务 + 一个礼品 + 时间窗 + 频次/弹窗。
CREATE TABLE activities (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    code           TEXT NOT NULL COLLATE NOCASE,
    title          TEXT NOT NULL,
    description    TEXT NOT NULL DEFAULT '',
    gift_id        INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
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
CREATE TABLE activity_tasks (
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE CASCADE,
    task_id     INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    PRIMARY KEY (activity_id, task_id)
);
-- table activity_claims
CREATE TABLE activity_claims (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    claim_uid   TEXT NOT NULL UNIQUE,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE RESTRICT,
    evidence    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(evidence)),
    claimed_at  INTEGER NOT NULL
);
-- table gift_code_batches
CREATE TABLE gift_code_batches (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_uid  TEXT NOT NULL UNIQUE,
    gift_id    INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    title      TEXT NOT NULL DEFAULT '',
    memo       TEXT NOT NULL DEFAULT '',
    quantity   INTEGER NOT NULL CHECK (quantity > 0),
    expires_at INTEGER,
    is_active  INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL
);
-- table gift_codes
CREATE TABLE gift_codes (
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
-- table gift_code_claims
CREATE TABLE gift_code_claims (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code_id     INTEGER NOT NULL REFERENCES gift_codes(id) ON DELETE CASCADE,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    gift_id     INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    redeemed_at INTEGER NOT NULL,
    UNIQUE (code_id, user_id)
);
-- table gift_issues
CREATE TABLE gift_issues (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    gift_id           INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    user_id           TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    activity_claim_id INTEGER UNIQUE REFERENCES activity_claims(id) ON DELETE CASCADE,
    code_claim_id     INTEGER UNIQUE REFERENCES gift_code_claims(id) ON DELETE CASCADE,
    status            TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'issued', 'failed')),
    issued_ref        TEXT,
    error             TEXT NOT NULL DEFAULT '',
    created_at        INTEGER NOT NULL,
    issued_at         INTEGER,
    CHECK ((activity_claim_id IS NOT NULL) <> (code_claim_id IS NOT NULL))
);
-- table quota_cards
CREATE TABLE quota_cards (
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

-- 1. Gifts and their token-model restrictions.
INSERT INTO gifts
    (id, code, kind, title, description, amount_micros, tokens, plan_code,
     valid_days, is_enabled, deleted_at, created_at, updated_at)
SELECT id, code, 'tokens', title, '', NULL, tokens, NULL,
       valid_days, is_enabled, deleted_at, created_at, updated_at
FROM reward_items;

INSERT INTO gift_models (gift_id, virtual_model_id)
SELECT item_id, virtual_model_id FROM reward_item_models;

-- 2. Tasks are the old gates, ids preserved.
INSERT INTO tasks
    (id, code, task_kind, params, title, description, is_enabled, deleted_at,
     created_at, updated_at)
SELECT id, code, gate_kind, params, title, description, is_enabled, deleted_at,
       created_at, updated_at
FROM reward_gates;

-- 3. Activities: old tasks and drops share the table. Task ids keep their id;
--    drop ids are offset by the largest task id so a claim can be mapped
--    without a temporary mapping table.
INSERT INTO activities
    (id, code, title, description, gift_id, starts_at, ends_at, daily_limit,
     per_user_limit, total_limit, popup, is_enabled, deleted_at, created_at, updated_at)
SELECT t.id,
       CASE WHEN EXISTS (SELECT 1 FROM reward_tasks t2 WHERE t2.code = t.code AND t2.id < t.id)
            THEN t.code || '-task-' || t.id ELSE t.code END,
       t.title, t.description,
       (SELECT g.item_id FROM reward_task_grants g WHERE g.task_id = t.id ORDER BY g.item_id LIMIT 1),
       t.starts_at, t.ends_at,
       CASE WHEN COALESCE(t.daily_limit, 0) > 0 THEN t.daily_limit ELSE NULL END,
       CASE WHEN COALESCE(t.daily_limit, 0) > 0 THEN t.per_user_limit ELSE 1 END,
       t.total_limit, 0, t.is_enabled, t.deleted_at, t.created_at, t.updated_at
FROM reward_tasks t
WHERE EXISTS (SELECT 1 FROM reward_task_grants g WHERE g.task_id = t.id);

INSERT INTO activities
    (id, code, title, description, gift_id, starts_at, ends_at, daily_limit,
     per_user_limit, total_limit, popup, is_enabled, deleted_at, created_at, updated_at)
SELECT (SELECT COALESCE(MAX(id), 0) FROM reward_tasks) + d.id,
       CASE WHEN EXISTS (SELECT 1 FROM activities a WHERE a.code = d.code AND a.deleted_at IS NULL)
            THEN d.code || '-drop-' || d.id ELSE d.code END,
       d.title, d.description,
       (SELECT g.item_id FROM reward_drop_grants g WHERE g.drop_id = d.id ORDER BY g.item_id LIMIT 1),
       d.starts_at, d.ends_at,
       CASE WHEN d.daily_limit IS NULL THEN 1
            WHEN d.daily_limit > 0 THEN d.daily_limit ELSE NULL END,
       CASE WHEN d.daily_limit IS NULL OR d.daily_limit > 0 THEN d.per_user_limit ELSE 1 END,
       d.total_limit, 1, d.is_enabled, d.deleted_at, d.created_at, d.updated_at
FROM reward_drops d
WHERE EXISTS (SELECT 1 FROM reward_drop_grants g WHERE g.drop_id = d.id);

-- Additional gifts of a legacy channel become disabled archival activities so
-- an already-claimed user cannot claim the remaining gifts a second time.
INSERT INTO activities
    (code, title, description, gift_id, starts_at, ends_at, daily_limit,
     per_user_limit, total_limit, popup, is_enabled, deleted_at, created_at, updated_at)
SELECT t.code || '-archived-' || t.id || '-' || g.item_id,
       t.title || ' (archived gift ' || g.item_id || ')', t.description, g.item_id,
       t.starts_at, t.ends_at, NULL, NULL, t.total_limit, 0, 0,
       COALESCE(t.deleted_at, CAST(strftime('%s','now') AS INTEGER)),
       t.created_at, t.updated_at
FROM reward_tasks t
JOIN reward_task_grants g ON g.task_id = t.id
WHERE g.item_id <> (SELECT g2.item_id FROM reward_task_grants g2 WHERE g2.task_id = t.id ORDER BY g2.item_id LIMIT 1);

INSERT INTO activities
    (code, title, description, gift_id, starts_at, ends_at, daily_limit,
     per_user_limit, total_limit, popup, is_enabled, deleted_at, created_at, updated_at)
SELECT d.code || '-archived-' || d.id || '-' || g.item_id,
       d.title || ' (archived gift ' || g.item_id || ')', d.description, g.item_id,
       d.starts_at, d.ends_at, NULL, NULL, d.total_limit, 0, 0,
       COALESCE(d.deleted_at, CAST(strftime('%s','now') AS INTEGER)),
       d.created_at, d.updated_at
FROM reward_drops d
JOIN reward_drop_grants g ON g.drop_id = d.id
WHERE g.item_id <> (SELECT g2.item_id FROM reward_drop_grants g2 WHERE g2.drop_id = d.id ORDER BY g2.item_id LIMIT 1);

-- 4. Activity tasks.
INSERT INTO activity_tasks (activity_id, task_id)
SELECT g.task_id, g.gate_id
FROM reward_task_gates g
WHERE EXISTS (SELECT 1 FROM activities a WHERE a.id = g.task_id);

INSERT INTO activity_tasks (activity_id, task_id)
SELECT (SELECT COALESCE(MAX(id), 0) FROM reward_tasks) + g.drop_id, g.gate_id
FROM reward_drop_gates g
WHERE EXISTS (SELECT 1 FROM activities a
              WHERE a.id = (SELECT COALESCE(MAX(id), 0) FROM reward_tasks) + g.drop_id);

-- 5. Claims keep their ids so quota cards keep pointing at them. Claims of
--    deleted users are dropped because the new table carries a users FK.
INSERT INTO activity_claims (id, claim_uid, user_id, activity_id, evidence, claimed_at)
SELECT c.id, c.claim_uid, c.user_id,
       CASE WHEN c.task_id IS NOT NULL THEN c.task_id
            ELSE (SELECT COALESCE(MAX(id), 0) FROM reward_tasks) + c.drop_id END,
       c.evidence, c.claimed_at
FROM reward_claims c
WHERE c.user_id IN (SELECT id FROM users)
  AND ((c.task_id IS NOT NULL AND EXISTS (SELECT 1 FROM reward_task_grants g WHERE g.task_id = c.task_id))
    OR (c.drop_id IS NOT NULL AND EXISTS (SELECT 1 FROM reward_drop_grants g WHERE g.drop_id = c.drop_id)));

-- 6. Quota cards: item_id becomes gift_id, claim_id keeps its value when the
--    claim survived the orphan-user filter.
INSERT INTO quota_cards
    (id, card_uid, user_id, gift_id, claim_id, title, tokens_total, tokens_used,
     valid_from, expires_at, revoked_at, created_at)
SELECT o.id, o.card_uid, o.user_id,
       CASE WHEN EXISTS (SELECT 1 FROM gifts g WHERE g.id = o.item_id) THEN o.item_id ELSE NULL END,
       CASE WHEN EXISTS (SELECT 1 FROM activity_claims c WHERE c.id = o.claim_id) THEN o.claim_id ELSE NULL END,
       o.title, o.tokens_total, o.tokens_used, o.valid_from, o.expires_at,
       o.revoked_at, o.created_at
FROM _quota_cards_old o
WHERE o.user_id IN (SELECT id FROM users);

DROP TABLE _quota_cards_old;

-- 7. Legacy balance redeem codes become one gift + one batch per face value.
INSERT INTO gifts
    (code, kind, title, description, amount_micros, tokens, plan_code,
     valid_days, is_enabled, deleted_at, created_at, updated_at)
SELECT '__legacy_balance_' || value_micros, 'balance',
       'Legacy balance ' || value_micros || ' micros', '', value_micros,
       NULL, NULL, 30, 1, NULL, MIN(created_at), MAX(created_at)
FROM wallet_redeem_codes
GROUP BY value_micros;

INSERT INTO gift_code_batches
    (batch_uid, gift_id, title, memo, quantity, expires_at, is_active, created_by, created_at)
SELECT '__legacy_batch_' || g.id, g.id, 'Legacy redeem batch', '',
       (SELECT COUNT(*) FROM wallet_redeem_codes c
        WHERE c.value_micros = g.amount_micros AND c.code_hash IS NOT NULL),
       NULL, 1,
       (SELECT c.created_by FROM wallet_redeem_codes c
        WHERE c.value_micros = g.amount_micros AND c.created_by IS NOT NULL LIMIT 1),
       (SELECT MIN(c.created_at) FROM wallet_redeem_codes c
        WHERE c.value_micros = g.amount_micros)
FROM gifts g
WHERE g.code LIKE '__legacy_balance_%';

INSERT INTO gift_codes
    (id, batch_id, code_hash, code_cipher, code_hint, max_uses, expires_at,
     is_active, created_at)
SELECT c.id, b.id, c.code_hash, c.code_cipher, c.code_hint, c.max_uses, NULL,
       c.is_active, c.created_at
FROM wallet_redeem_codes c
JOIN gifts g ON g.amount_micros = c.value_micros AND g.code LIKE '__legacy_balance_%'
JOIN gift_code_batches b ON b.gift_id = g.id
WHERE c.code_hash IS NOT NULL;

INSERT INTO gift_code_claims (code_id, user_id, gift_id, redeemed_at)
SELECT cl.code_id, cl.user_id, b.gift_id, cl.redeemed_at
FROM wallet_redeem_code_claims cl
JOIN gift_codes gc ON gc.id = cl.code_id
JOIN gift_code_batches b ON b.id = gc.batch_id
WHERE cl.user_id IS NOT NULL AND cl.user_id IN (SELECT id FROM users);

-- 8. Retire the superseded tables.
DROP TABLE reward_task_grants;
DROP TABLE reward_task_gates;
DROP TABLE reward_drop_grants;
DROP TABLE reward_drop_gates;
DROP TABLE reward_claims;
DROP TABLE reward_tasks;
DROP TABLE reward_drops;
DROP TABLE reward_gates;
DROP TABLE reward_item_models;
DROP TABLE reward_items;
DROP TABLE wallet_redeem_code_claims;
DROP TABLE wallet_redeem_codes;

-- 9. Indexes (identical to the baseline).
CREATE INDEX idx_quota_cards_user ON quota_cards(user_id, expires_at, id);
-- index idx_gifts_live
CREATE INDEX idx_gifts_live ON gifts(is_enabled, deleted_at);
CREATE UNIQUE INDEX ux_gifts_code ON gifts(code) WHERE deleted_at IS NULL;
-- index idx_gift_models_model
CREATE INDEX idx_gift_models_model ON gift_models(virtual_model_id, gift_id);
-- index idx_tasks_live
CREATE INDEX idx_tasks_live ON tasks(is_enabled, deleted_at);
CREATE UNIQUE INDEX ux_tasks_code ON tasks(code) WHERE deleted_at IS NULL;
-- index idx_activities_live
CREATE INDEX idx_activities_live ON activities(is_enabled, deleted_at, popup);
CREATE UNIQUE INDEX ux_activities_code ON activities(code) WHERE deleted_at IS NULL;
CREATE INDEX idx_activities_gift ON activities(gift_id);
-- index idx_activity_tasks_task
CREATE INDEX idx_activity_tasks_task ON activity_tasks(task_id);
-- index idx_activity_claims_activity
CREATE INDEX idx_activity_claims_activity ON activity_claims(activity_id, claimed_at);
CREATE INDEX idx_activity_claims_user_activity ON activity_claims(user_id, activity_id, claimed_at);
CREATE INDEX idx_activity_claims_user ON activity_claims(user_id, claimed_at);
-- index idx_gift_code_batches_gift
CREATE INDEX idx_gift_code_batches_gift ON gift_code_batches(gift_id, created_at);
-- index idx_gift_codes_batch
CREATE INDEX idx_gift_codes_batch ON gift_codes(batch_id);
CREATE INDEX idx_gift_codes_status ON gift_codes(is_active, expires_at);
-- index idx_gift_code_claims_code
CREATE INDEX idx_gift_code_claims_code ON gift_code_claims(code_id);
CREATE INDEX idx_gift_code_claims_user ON gift_code_claims(user_id, redeemed_at);
-- index idx_gift_issues_status
CREATE INDEX idx_gift_issues_status ON gift_issues(status, created_at);
CREATE INDEX idx_gift_issues_user ON gift_issues(user_id, created_at);

PRAGMA foreign_key_check;
