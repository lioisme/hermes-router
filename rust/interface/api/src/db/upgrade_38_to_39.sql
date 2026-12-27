-- 38 -> 39: marketing batches become archiveable instead of hard-deletable.
--
-- Deleting a gift code batch used to cascade through codes, claims and
-- gift_issues, erasing fulfillment history and dangling wallet ref_id anchors.
-- The batch now records deleted_at and is hidden/disabled; history stays.
ALTER TABLE gift_code_batches ADD COLUMN deleted_at INTEGER;

-- T4: 单凭证并发/ RPM / TPM 限额（0 = 不限）。
ALTER TABLE channel_credentials ADD COLUMN max_concurrency INTEGER NOT NULL DEFAULT 0 CHECK (max_concurrency >= 0);
ALTER TABLE channel_credentials ADD COLUMN rpm INTEGER NOT NULL DEFAULT 0 CHECK (rpm >= 0);
ALTER TABLE channel_credentials ADD COLUMN tpm INTEGER NOT NULL DEFAULT 0 CHECK (tpm >= 0);

-- T5: 通用安全护栏策略与实例绑定。
CREATE TABLE guardrail_policies (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    policy_key  TEXT UNIQUE,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    builtin     INTEGER NOT NULL DEFAULT 0 CHECK (builtin IN (0, 1)),
    config_json TEXT NOT NULL CHECK (json_valid(config_json)),
    revision    INTEGER NOT NULL DEFAULT 1,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE TABLE provider_instance_guardrail_policies (
    provider_instance_id INTEGER NOT NULL REFERENCES provider_instances(id) ON DELETE CASCADE,
    policy_id            INTEGER NOT NULL REFERENCES guardrail_policies(id) ON DELETE RESTRICT,
    PRIMARY KEY (provider_instance_id, policy_id)
);
