-- 36 -> 37: routing policies become columns of their owners; explicit route order.
--
-- * The policy registry (routing_policies) mixed two unrelated policy families in
--   one `kind` column: route policies (bound by platform models) and credential
--   policies (bound by providers). After the convergence both families contain
--   `ordered` and `weighted`, so one string could no longer say which family it
--   belonged to, and every request paid a database round trip to resolve it.
--   A policy is now a column of the row that uses it:
--     virtual_models.routing_policy      ('ordered' | 'weighted'), default ordered
--     channels.credential_policy         ('rotate' | 'ordered' | 'weighted'), default rotate
-- * Retired policy kinds are folded into the nearest surviving policy:
--     failover, least_cost                       -> ordered
--     priority_weight, weighted_round_robin,
--     random, least_inflight                     -> weighted
--     credential_major, round_robin_endpoint_major,
--     weighted_random, fill_first                -> rotate
--   A model bound to an inactive policy row keeps the previous semantics of
--   `resolve_route_kind` (inactive row = default).
-- * virtual_model_routes.position gives `ordered` its sequence. Creation order is
--   the only stable evidence of the operator's intent, so position follows id
--   within each platform model. priority/weight stay untouched for `weighted`.
-- * channel_credentials gain priority / weight / position for the credential policy.
--   Existing credentials all get the same values so `rotate` behaves as before.
--
-- The rebuilt tables and their indexes reuse the DDL exported from
-- db/schema_baseline.sql, so a fresh database and an upgraded one get the same shape.
--
-- Shape-gated by the presence of routing_policies in db_init.rs.

-- 1. routing_policies is a parent of virtual_models and channels. Both children
--    are rebuilt without the registry column, then the registry is dropped.
CREATE TABLE virtual_models_v37 (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    name              TEXT NOT NULL UNIQUE,
    description       TEXT NOT NULL DEFAULT '',
    -- 分流策略(OGANESSON_V1 T3.1:策略是使用方的属性;两值闭集,缺省 ordered)
    routing_policy TEXT NOT NULL DEFAULT 'ordered'
        CHECK (routing_policy IN ('ordered', 'weighted')),
    is_active         INTEGER NOT NULL DEFAULT 1,
    created_at        INTEGER NOT NULL,
    input_price       INTEGER NOT NULL DEFAULT 0 CHECK (input_price  BETWEEN 0 AND 1000000000000),
    output_price      INTEGER NOT NULL DEFAULT 0 CHECK (output_price BETWEEN 0 AND 1000000000000),
    cache_price       INTEGER NOT NULL DEFAULT 0 CHECK (cache_price  BETWEEN 0 AND 1000000000000),
    model_tier        TEXT NOT NULL DEFAULT 'normal'
                      CHECK (model_tier IN ('normal','test','free')),
    price_sync_locked INTEGER NOT NULL DEFAULT 0
, pricing_mode TEXT NOT NULL DEFAULT 'per_token'
    CHECK (pricing_mode IN ('per_token', 'per_request')), price_per_request_micros INTEGER NOT NULL DEFAULT 0
    CHECK (price_per_request_micros >= 0), context_window INTEGER, max_output_tokens INTEGER, cache_write_price INTEGER NOT NULL DEFAULT 0, price_source TEXT, price_source_ref TEXT, price_synced_at INTEGER, publisher_user_id TEXT REFERENCES users(id) ON DELETE SET NULL, sale_multiplier_ppm INTEGER NOT NULL DEFAULT 1000000
    CHECK (sale_multiplier_ppm >= 0), purchase_multiplier_ppm INTEGER NOT NULL DEFAULT 1000000
    CHECK (purchase_multiplier_ppm >= 0 AND purchase_multiplier_ppm <= sale_multiplier_ppm), price_version_id INTEGER
    REFERENCES price_versions(id) ON DELETE SET NULL,
    input_modalities TEXT,
    output_modalities TEXT,
    tags TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(tags)),
    -- 显式厂商键(空 = 回落 model_vendor_rules 的按名派生)
    vendor_key TEXT,
    metadata_sync_locked INTEGER NOT NULL DEFAULT 0 CHECK (metadata_sync_locked IN (0,1)),
    metadata_synced_at INTEGER);

INSERT INTO virtual_models_v37
SELECT
    m.id, m.name, m.description,
    CASE
        WHEN p.id IS NULL OR p.is_active = 0 THEN 'ordered'
        WHEN p.kind IN ('failover', 'least_cost', 'ordered') THEN 'ordered'
        ELSE 'weighted'
    END,
    m.is_active, m.created_at, m.input_price, m.output_price, m.cache_price, m.model_tier,
    m.price_sync_locked, m.pricing_mode, m.price_per_request_micros, m.context_window,
    m.max_output_tokens, m.cache_write_price, m.price_source, m.price_source_ref,
    m.price_synced_at, m.publisher_user_id, m.sale_multiplier_ppm, m.purchase_multiplier_ppm,
    m.price_version_id, m.input_modalities, m.output_modalities, m.tags, m.vendor_key,
    m.metadata_sync_locked, m.metadata_synced_at
FROM virtual_models m
LEFT JOIN routing_policies p ON p.id = m.routing_policy_id;

CREATE TABLE channels_v37 (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    slug            TEXT NOT NULL,
    user_agent      TEXT NOT NULL DEFAULT '',
    is_active       INTEGER NOT NULL DEFAULT 1,
    -- 元数据默认(API create 路径不显式携带;epoch 形态 DEFAULT,V2 口径一致)
    created_at      INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)),
    updated_at      INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)),
    credential_policy TEXT NOT NULL DEFAULT 'rotate'
        CHECK (credential_policy IN ('rotate', 'ordered', 'weighted')), protocols TEXT NOT NULL DEFAULT '[]', user_agent_strategy TEXT NOT NULL DEFAULT 'built_in' CHECK (user_agent_strategy IN ('built_in', 'passthrough', 'gateway_default', 'custom')));

INSERT INTO channels_v37
SELECT
    c.id, c.slug, c.user_agent, c.is_active, c.created_at, c.updated_at,
    CASE
        WHEN p.id IS NULL OR p.is_active = 0 THEN 'rotate'
        WHEN p.kind = 'ordered' THEN 'ordered'
        WHEN p.kind = 'weighted' THEN 'weighted'
        ELSE 'rotate'
    END,
    c.protocols, c.user_agent_strategy
FROM channels c
LEFT JOIN routing_policies p ON p.id = c.attempt_policy_id;

DROP TABLE virtual_models;
DROP TABLE channels;
ALTER TABLE virtual_models_v37 RENAME TO virtual_models;
ALTER TABLE channels_v37 RENAME TO channels;
CREATE INDEX idx_virtual_models_publisher ON virtual_models(publisher_user_id);
CREATE UNIQUE INDEX idx_channels_slug ON channels(slug);
DROP TABLE routing_policies;

-- 2. Explicit route order. Creation order within each platform model. The table
--    is rebuilt so `position` sits where the baseline puts it.
CREATE TABLE virtual_model_routes_v37 (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    virtual_model_id INTEGER NOT NULL REFERENCES virtual_models(id) ON DELETE CASCADE,
    physical_model_id INTEGER NOT NULL REFERENCES physical_models(id) ON DELETE CASCADE,
    weight           INTEGER NOT NULL DEFAULT 100,
    priority         INTEGER NOT NULL DEFAULT 0,
    -- 分流位置(OGANESSON_V1 T3.1:`ordered` 策略的序键,每个平台模型内从 0 起连续)
    position         INTEGER NOT NULL DEFAULT 0,
    is_active        INTEGER NOT NULL DEFAULT 1,
    UNIQUE(virtual_model_id, physical_model_id)
);

INSERT INTO virtual_model_routes_v37
SELECT
    r.id, r.virtual_model_id, r.physical_model_id, r.weight, r.priority,
    (SELECT COUNT(*) FROM virtual_model_routes earlier
     WHERE earlier.virtual_model_id = r.virtual_model_id AND earlier.id < r.id),
    r.is_active
FROM virtual_model_routes r;

DROP TABLE virtual_model_routes;
ALTER TABLE virtual_model_routes_v37 RENAME TO virtual_model_routes;
CREATE INDEX idx_routes_physical_active     ON virtual_model_routes(physical_model_id, is_active);

-- 3. Scheduling facts for the credential policy. Equal values keep `rotate`
--    behaving exactly as the pre-upgrade rotation did.
ALTER TABLE channel_credentials ADD COLUMN priority INTEGER NOT NULL DEFAULT 0;
ALTER TABLE channel_credentials ADD COLUMN weight INTEGER NOT NULL DEFAULT 1;
ALTER TABLE channel_credentials ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
UPDATE channel_credentials SET position = (
    SELECT COUNT(*) FROM channel_credentials earlier
    WHERE earlier.channel_id = channel_credentials.channel_id
      AND earlier.id < channel_credentials.id
);
