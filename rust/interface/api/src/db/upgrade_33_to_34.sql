-- 33 -> 34: activities and gift-code batches carry many gifts; one claim
-- issues one gift_issues row per gift.
--
-- Old tables are rebuilt because SQLite cannot drop a column in place with the
-- FK/CHECK shapes below; every new object is byte-identical to
-- schema_baseline.sql generation 34 (schema_object_set parity).
PRAGMA foreign_keys = OFF;

-- 1. Join tables. Existing rows keep their single gift as the first member.
CREATE TABLE IF NOT EXISTS activity_gifts (
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE CASCADE,
    gift_id     INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    PRIMARY KEY (activity_id, gift_id)
);
INSERT OR IGNORE INTO activity_gifts (activity_id, gift_id)
SELECT id, gift_id FROM activities;

CREATE TABLE IF NOT EXISTS gift_code_batch_gifts (
    batch_id INTEGER NOT NULL REFERENCES gift_code_batches(id) ON DELETE CASCADE,
    gift_id  INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    PRIMARY KEY (batch_id, gift_id)
);
INSERT OR IGNORE INTO gift_code_batch_gifts (batch_id, gift_id)
SELECT id, gift_id FROM gift_code_batches;

-- 2. activities: drop gift_id; the authoritative set is activity_gifts.
CREATE TABLE _activities_old AS SELECT * FROM activities;
DROP TABLE activities;
CREATE TABLE activities (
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
INSERT INTO activities
    (id, code, title, description, starts_at, ends_at, daily_limit,
     per_user_limit, total_limit, popup, is_enabled, deleted_at, created_at, updated_at)
SELECT id, code, title, description, starts_at, ends_at, daily_limit,
       per_user_limit, total_limit, popup, is_enabled, deleted_at, created_at, updated_at
FROM _activities_old;
DROP TABLE _activities_old;
CREATE INDEX IF NOT EXISTS idx_activities_live ON activities(is_enabled, deleted_at, popup);
CREATE UNIQUE INDEX IF NOT EXISTS ux_activities_code ON activities(code) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_activity_gifts_gift ON activity_gifts(gift_id);

-- 3. gift_code_batches: drop gift_id; the authoritative set is gift_code_batch_gifts.
CREATE TABLE _gift_code_batches_old AS SELECT * FROM gift_code_batches;
DROP TABLE gift_code_batches;
CREATE TABLE gift_code_batches (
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
INSERT INTO gift_code_batches
    (id, batch_uid, title, memo, quantity, expires_at, is_active, created_by, created_at)
SELECT id, batch_uid, title, memo, quantity, expires_at, is_active, created_by, created_at
FROM _gift_code_batches_old;
DROP TABLE _gift_code_batches_old;
CREATE INDEX IF NOT EXISTS idx_gift_code_batch_gifts_gift ON gift_code_batch_gifts(gift_id);

-- 4. gift_code_claims: the per-claim gift is now recorded by gift_issues.
CREATE TABLE _gift_code_claims_old AS SELECT * FROM gift_code_claims;
DROP TABLE gift_code_claims;
CREATE TABLE gift_code_claims (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code_id     INTEGER NOT NULL REFERENCES gift_codes(id) ON DELETE CASCADE,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    redeemed_at INTEGER NOT NULL,
    UNIQUE (code_id, user_id)
);
INSERT INTO gift_code_claims (id, code_id, user_id, redeemed_at)
SELECT id, code_id, user_id, redeemed_at FROM _gift_code_claims_old;
DROP TABLE _gift_code_claims_old;
CREATE INDEX IF NOT EXISTS idx_gift_code_claims_code ON gift_code_claims(code_id);
CREATE INDEX IF NOT EXISTS idx_gift_code_claims_user ON gift_code_claims(user_id, redeemed_at);

-- 5. gift_issues: one row per (claim, gift); drop the single-issue UNIQUEs.
CREATE TABLE _gift_issues_old AS SELECT * FROM gift_issues;
DROP TABLE gift_issues;
CREATE TABLE gift_issues (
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
INSERT INTO gift_issues
    (id, gift_id, user_id, activity_claim_id, code_claim_id, status, issued_ref, error, created_at, issued_at)
SELECT id, gift_id, user_id, activity_claim_id, code_claim_id, status, issued_ref, error, created_at, issued_at
FROM _gift_issues_old;
DROP TABLE _gift_issues_old;
CREATE INDEX IF NOT EXISTS idx_gift_issues_status ON gift_issues(status, created_at);
CREATE INDEX IF NOT EXISTS idx_gift_issues_user ON gift_issues(user_id, created_at);
