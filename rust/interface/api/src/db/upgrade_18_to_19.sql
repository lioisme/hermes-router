BEGIN IMMEDIATE;
-- 18 -> 19: OpenAI Videos async task persistence.
CREATE TABLE video_tasks (
    id                  TEXT PRIMARY KEY,
    user_id             TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    api_key_id          INTEGER,
    virtual_model_id    INTEGER,
    physical_model_id   INTEGER,
    channel_id          INTEGER,
    credential_id       INTEGER,
    endpoint_id         INTEGER,
    request_id          TEXT NOT NULL UNIQUE,
    upstream_task_id    TEXT NOT NULL,
    upstream_request_id TEXT,
    model               TEXT NOT NULL,
    status              TEXT NOT NULL
                        CHECK (status IN ('queued', 'in_progress', 'completed', 'failed')),
    progress            INTEGER CHECK (progress BETWEEN 0 AND 100),
    seconds             INTEGER,
    size                TEXT,
    error               TEXT,
    quote_micros        INTEGER NOT NULL DEFAULT 0 CHECK (quote_micros >= 0),
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    completed_at        INTEGER,
    expires_at          INTEGER NOT NULL
);
CREATE INDEX idx_video_tasks_user ON video_tasks(user_id, created_at DESC);
CREATE INDEX idx_video_tasks_expiry ON video_tasks(expires_at);
COMMIT;
