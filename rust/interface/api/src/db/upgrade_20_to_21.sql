BEGIN IMMEDIATE;
-- 20 -> 21: persistent credential service state (TELLURIUM H2.2).
CREATE TABLE provider_credential_health (
    credential_id   INTEGER PRIMARY KEY REFERENCES channel_credentials(id) ON DELETE CASCADE,
    state           TEXT NOT NULL DEFAULT 'active'
                    CHECK (state IN ('active','cooling','disabled','retired')),
    reason          TEXT NOT NULL DEFAULT '',
    cooldown_until  INTEGER,
    failure_streak  INTEGER NOT NULL DEFAULT 0 CHECK (failure_streak >= 0),
    last_success_at INTEGER,
    updated_at      INTEGER NOT NULL
);
CREATE INDEX idx_provider_credential_health_state
    ON provider_credential_health(state, cooldown_until);
COMMIT;
