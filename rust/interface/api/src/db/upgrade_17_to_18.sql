BEGIN IMMEDIATE;
-- 17 -> 18: MAGPIE schema drift repair (model_tags / vendor_key / model_catalog_sources).
-- Runs only on a database whose model_catalog_sources still has proxy_kind.
CREATE TEMP TABLE _vm17 AS SELECT * FROM virtual_models;
DROP TABLE virtual_models;
CREATE TABLE "virtual_models" (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    name              TEXT NOT NULL UNIQUE,
    description       TEXT NOT NULL DEFAULT '',
    -- 策略注册表行(NULL = 缺省 priority_weight)
    routing_policy_id INTEGER NULL REFERENCES routing_policies(id) ON DELETE SET NULL,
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
INSERT INTO virtual_models (id, name, description, routing_policy_id, is_active, created_at, input_price, output_price, cache_price, model_tier, price_sync_locked, pricing_mode, price_per_request_micros, context_window, max_output_tokens, cache_write_price, price_source, price_source_ref, price_synced_at, publisher_user_id, sale_multiplier_ppm, purchase_multiplier_ppm, price_version_id, input_modalities, output_modalities, tags, metadata_sync_locked, metadata_synced_at) SELECT id, name, description, routing_policy_id, is_active, created_at, input_price, output_price, cache_price, model_tier, price_sync_locked, pricing_mode, price_per_request_micros, context_window, max_output_tokens, cache_write_price, price_source, price_source_ref, price_synced_at, publisher_user_id, sale_multiplier_ppm, purchase_multiplier_ppm, price_version_id, input_modalities, output_modalities, tags, metadata_sync_locked, metadata_synced_at FROM _vm17;
DROP TABLE _vm17;
CREATE INDEX idx_virtual_models_publisher ON virtual_models(publisher_user_id);

CREATE TEMP TABLE _mcs17 AS
  SELECT kind, enabled, url, priority, unit, parser, last_run_at, last_error, etag, last_modified FROM model_catalog_sources
  WHERE kind IN ('models_dev','provider_models','preset');
DROP TABLE model_catalog_sources;
CREATE TABLE model_catalog_sources (
    kind          TEXT PRIMARY KEY CHECK (kind IN (
                      'models_dev', 'provider_models', 'preset')),
    enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    url           TEXT NOT NULL,
    priority      INTEGER NOT NULL,
    unit          TEXT NOT NULL CHECK (unit IN ('per_token', 'per_million')),
    parser        TEXT NOT NULL,
    last_run_at   INTEGER,
    last_error    TEXT,
    etag          TEXT,
    last_modified TEXT
);
INSERT INTO model_catalog_sources (kind, enabled, url, priority, unit, parser, last_run_at, last_error, etag, last_modified) SELECT kind, enabled, url, priority, unit, parser, last_run_at, last_error, etag, last_modified FROM _mcs17;
DROP TABLE _mcs17;

CREATE TABLE model_tags (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    color       TEXT,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)),
    created_at  INTEGER NOT NULL
);

COMMIT;
