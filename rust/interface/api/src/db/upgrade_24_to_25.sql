-- 24 -> 25: unified credential/model lifecycle + marketing claim limits/gate notes.
--
-- credential health: four states -> three (retired folds into disabled), plus
-- cooldown_count/last_failure_at so repeated cooling can escalate to a breaker.
-- A table rebuild is required because SQLite cannot alter a CHECK constraint.
ALTER TABLE provider_credential_health RENAME TO provider_credential_health_old;
CREATE TABLE provider_credential_health (
    credential_id   INTEGER PRIMARY KEY REFERENCES channel_credentials(id) ON DELETE CASCADE,
    state           TEXT NOT NULL DEFAULT 'active'
                    CHECK (state IN ('active','cooling','disabled')),
    reason          TEXT NOT NULL DEFAULT '',
    cooldown_until  INTEGER,
    failure_streak  INTEGER NOT NULL DEFAULT 0 CHECK (failure_streak >= 0),
    last_success_at INTEGER,
    updated_at      INTEGER NOT NULL, cooldown_count INTEGER NOT NULL DEFAULT 0 CHECK (cooldown_count >= 0), last_failure_at INTEGER
);
INSERT INTO provider_credential_health
    (credential_id, state, reason, cooldown_until, failure_streak,
     last_success_at, updated_at, cooldown_count, last_failure_at)
SELECT credential_id,
       CASE state WHEN 'retired' THEN 'disabled' ELSE state END,
       reason, cooldown_until, failure_streak, last_success_at, updated_at, 0, NULL
FROM provider_credential_health_old;
DROP TABLE provider_credential_health_old;
CREATE INDEX idx_provider_credential_health_state
    ON provider_credential_health(state, cooldown_until);

-- Upstream-model lifecycle: keyed by physical model, never by channel/credential.
CREATE TABLE physical_model_health (
    physical_model_id INTEGER PRIMARY KEY REFERENCES physical_models(id) ON DELETE CASCADE,
    state             TEXT NOT NULL DEFAULT 'active'
                      CHECK (state IN ('active','cooling','disabled')),
    reason            TEXT NOT NULL DEFAULT '',
    cooldown_until    INTEGER,
    failure_streak    INTEGER NOT NULL DEFAULT 0 CHECK (failure_streak >= 0),
    cooldown_count    INTEGER NOT NULL DEFAULT 0 CHECK (cooldown_count >= 0),
    last_success_at   INTEGER,
    last_failure_at   INTEGER,
    updated_at        INTEGER NOT NULL
);
CREATE INDEX idx_physical_model_health_state
    ON physical_model_health(state, cooldown_until);

-- Marketing: task/drop-wide and per-user lifetime caps (NULL = unlimited).
ALTER TABLE reward_tasks ADD COLUMN total_limit INTEGER CHECK (total_limit IS NULL OR total_limit >= 0);
ALTER TABLE reward_tasks ADD COLUMN per_user_limit INTEGER CHECK (per_user_limit IS NULL OR per_user_limit >= 0);
ALTER TABLE reward_drops ADD COLUMN total_limit INTEGER CHECK (total_limit IS NULL OR total_limit >= 0);
ALTER TABLE reward_drops ADD COLUMN per_user_limit INTEGER CHECK (per_user_limit IS NULL OR per_user_limit >= 0);
-- Gate explanation shown to users so they can reach the condition, not just see it.
ALTER TABLE reward_gates ADD COLUMN description TEXT NOT NULL DEFAULT '';
