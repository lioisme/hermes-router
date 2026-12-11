-- 27 -> 28: four-state health for credentials and platform-model routes.
--
-- active / cooling (TTL) / open (TTL) / retired (permanent).
-- Legacy `disabled` rows become `retired`; they require an explicit reset.
ALTER TABLE provider_credential_health RENAME TO provider_credential_health_old;
CREATE TABLE provider_credential_health (
    credential_id   INTEGER PRIMARY KEY REFERENCES channel_credentials(id) ON DELETE CASCADE,
    state           TEXT NOT NULL DEFAULT 'active'
                    CHECK (state IN ('active','cooling','open','retired')),
    reason          TEXT NOT NULL DEFAULT '',
    cooldown_until  INTEGER,
    failure_streak  INTEGER NOT NULL DEFAULT 0 CHECK (failure_streak >= 0),
    last_success_at INTEGER,
    updated_at      INTEGER NOT NULL,
    cooldown_count  INTEGER NOT NULL DEFAULT 0 CHECK (cooldown_count >= 0),
    open_count      INTEGER NOT NULL DEFAULT 0 CHECK (open_count >= 0),
    last_failure_at INTEGER
);
INSERT INTO provider_credential_health
    (credential_id, state, reason, cooldown_until, failure_streak, last_success_at,
     updated_at, cooldown_count, open_count, last_failure_at)
SELECT credential_id,
       CASE state WHEN 'disabled' THEN 'retired' ELSE state END,
       reason, cooldown_until, failure_streak, last_success_at,
       updated_at, cooldown_count, 0, last_failure_at
FROM provider_credential_health_old;
DROP TABLE provider_credential_health_old;
CREATE INDEX idx_provider_credential_health_state
    ON provider_credential_health(state, cooldown_until);

CREATE TABLE virtual_model_route_health (
    route_id        INTEGER PRIMARY KEY REFERENCES virtual_model_routes(id) ON DELETE CASCADE,
    state           TEXT NOT NULL DEFAULT 'active'
                    CHECK (state IN ('active','cooling','open','retired')),
    reason          TEXT NOT NULL DEFAULT '',
    cooldown_until  INTEGER,
    failure_streak  INTEGER NOT NULL DEFAULT 0 CHECK (failure_streak >= 0),
    cooldown_count  INTEGER NOT NULL DEFAULT 0 CHECK (cooldown_count >= 0),
    open_count      INTEGER NOT NULL DEFAULT 0 CHECK (open_count >= 0),
    last_success_at INTEGER,
    last_failure_at INTEGER,
    updated_at      INTEGER NOT NULL
);
CREATE INDEX idx_virtual_model_route_health_state
    ON virtual_model_route_health(state, cooldown_until);

DROP TABLE IF EXISTS physical_model_health;
