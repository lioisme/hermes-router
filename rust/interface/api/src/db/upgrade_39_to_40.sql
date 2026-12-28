-- 39 -> 40: guardrail audit events + retire legacy global security fence.
--
-- Events are append-only and deliberately carry metadata only (no prompt/response
-- text, no tool arguments, no secrets). Snapshot names keep logs readable after a
-- provider instance or upstream model is deleted.

CREATE TABLE guardrail_events (
    id                      INTEGER PRIMARY KEY AUTOINCREMENT,
    schema_version          INTEGER NOT NULL DEFAULT 1,
    request_id              TEXT NOT NULL,
    attempt_seq             INTEGER NOT NULL DEFAULT 0,
    provider_instance_id    INTEGER NULL,
    provider_instance_name  TEXT NOT NULL DEFAULT '',
    upstream_model_id       INTEGER NULL,
    upstream_model_name     TEXT NOT NULL DEFAULT '',
    stage                   TEXT NOT NULL CHECK (stage IN ('input', 'output')),
    action                  TEXT NOT NULL CHECK (action IN ('none', 'audit', 'block')),
    outcome                 TEXT NOT NULL CHECK (outcome IN ('clear', 'audit', 'block', 'error')),
    policies_json           TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(policies_json)),
    findings_json           TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(findings_json)),
    detail                  TEXT NOT NULL DEFAULT '',
    elapsed_us              INTEGER NOT NULL DEFAULT 0,
    created_at              INTEGER NOT NULL
);

CREATE INDEX idx_guardrail_events_request ON guardrail_events(request_id, id);
CREATE INDEX idx_guardrail_events_created ON guardrail_events(created_at);
CREATE INDEX idx_guardrail_events_instance ON guardrail_events(provider_instance_id, created_at);

-- One-time, opt-in legacy migration: only instances whose own config explicitly
-- opted in, and only while the old global switch was explicitly on.
INSERT OR IGNORE INTO provider_instance_guardrail_policies (provider_instance_id, policy_id)
SELECT pi.id, gp.id
FROM provider_instances pi
JOIN guardrail_policies gp ON gp.policy_key = 'core-safety'
WHERE COALESCE((SELECT value FROM system_settings WHERE key = 'security_fence_enabled'), 'false') = 'true'
  AND json_valid(pi.config)
  AND COALESCE(json_extract(pi.config, '$.security_fence'), 0) = 1;

UPDATE provider_instances
SET config = json_remove(config, '$.security_fence')
WHERE json_valid(config) AND json_extract(config, '$.security_fence') IS NOT NULL;

DELETE FROM system_settings
WHERE key IN (
    'security_fence_enabled',
    'security_fence_malware',
    'security_fence_fraud_abuse',
    'security_fence_prohibited_material',
    'security_fence_rules',
    'security_fence_template_zh',
    'security_fence_template_en',
    'security_fence_defensive_exempt'
);
