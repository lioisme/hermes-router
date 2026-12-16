-- 31 -> 32: per-session entity. Access/refresh JWTs carry sid; refresh jti is
-- stored and rotated. The retired used_refresh_jti table is dropped.

PRAGMA foreign_keys = OFF;

DROP INDEX IF EXISTS idx_used_refresh_jti_exp;
DROP TABLE IF EXISTS used_refresh_jti;

-- table user_sessions
-- PROMOTION_V1(2026-12-13 业主令⑨):逐会话实体;access/refresh 均带 sid,
-- refresh 轮换 jti,会话可单条/批量吊销或删除。
CREATE TABLE user_sessions (
    id             TEXT PRIMARY KEY,
    user_id        TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    refresh_jti    TEXT NOT NULL,
    user_agent     TEXT NOT NULL DEFAULT '',
    ip             TEXT NOT NULL DEFAULT '',
    created_at     INTEGER NOT NULL,
    last_seen_at   INTEGER NOT NULL,
    expires_at     INTEGER NOT NULL,
    revoked_at     INTEGER,
    revoked_reason TEXT NOT NULL DEFAULT ''
);

-- index idx_user_sessions_user
CREATE INDEX idx_user_sessions_user ON user_sessions(user_id, revoked_at, expires_at);
CREATE INDEX idx_user_sessions_expiry ON user_sessions(expires_at);

PRAGMA foreign_key_check;
