-- Hermes Router schema baseline (generation 35).
-- Schema single source for brand-new installations; batch revisions edit
-- this file directly (runtime migration system retired, UNQUADBIUM_V1 令③).
-- Upgrading an existing database = one-time MANUAL migration, never auto:
-- `hermes-router migrate` (sqlite_master parity, fail-closed) after the one-time manual migration.
PRAGMA foreign_keys = OFF;
BEGIN TRANSACTION;
-- table admin_events
CREATE TABLE admin_events (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    actor_id    TEXT NOT NULL,
    method      TEXT NOT NULL,
    path        TEXT NOT NULL,
    detail_json TEXT NOT NULL DEFAULT '{}',
    ip          TEXT NOT NULL DEFAULT '',
    at          INTEGER NOT NULL
);
-- table admin_mint_requests
CREATE TABLE admin_mint_requests (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    kind            TEXT NOT NULL CHECK (kind IN ('wallet_adjust')),
    target_user_id  TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    amount_micros   INTEGER NOT NULL CHECK (amount_micros <> 0),
    memo            TEXT NOT NULL DEFAULT '',
    status          TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'approved', 'rejected')),
    requested_by    TEXT NOT NULL,
    decided_by      TEXT,
    decided_at      INTEGER,
    created_at      INTEGER NOT NULL
);
-- table announcement_reads
CREATE TABLE announcement_reads (
    announcement_id INTEGER NOT NULL REFERENCES announcements(id) ON DELETE CASCADE,
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    version         INTEGER NOT NULL,
    first_viewed_at INTEGER NOT NULL,
    read_at         INTEGER,
    PRIMARY KEY (announcement_id, user_id)
);
-- table announcements
CREATE TABLE announcements (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    uid           TEXT NOT NULL UNIQUE,
    title         TEXT NOT NULL,
    body          TEXT NOT NULL,
    category      TEXT NOT NULL DEFAULT 'notice'
        CHECK (category IN ('notice', 'maintenance', 'feature', 'security')),
    level         TEXT NOT NULL DEFAULT 'normal'
        CHECK (level IN ('normal', 'important', 'critical')),
    presentation  TEXT NOT NULL DEFAULT 'center'
        CHECK (presentation IN ('center', 'popup')),
    status        TEXT NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'published', 'withdrawn')),
    version       INTEGER NOT NULL DEFAULT 1,
    published_at  INTEGER,
    expires_at    INTEGER,
    created_by    TEXT,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);
-- table api_keys
CREATE TABLE "api_keys" (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id      TEXT NOT NULL REFERENCES "users"(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    key_prefix   TEXT NOT NULL,
    key_hash     TEXT NOT NULL UNIQUE,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER,
    key_cipher   BLOB,
    is_active    INTEGER NOT NULL DEFAULT 1,
    key_suffix   TEXT NULL
);
-- table auth_events
CREATE TABLE "auth_events" (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    TEXT REFERENCES users(id) ON DELETE SET NULL,
    username   TEXT NOT NULL DEFAULT '',
    event      TEXT NOT NULL CHECK (event IN
        ('register','login','login_failed','oauth_login','oauth_signup',
         'oauth_linked','oauth_unlinked',
         'password_changed','password_reset_requested','password_reset_completed',
         'email_changed','email_verified','username_changed',
         'api_key_created','api_key_updated','api_key_revoked','api_key_revealed',
         'session_revoked','invite_redeemed')),
    ip         TEXT NOT NULL DEFAULT '',
    user_agent TEXT NOT NULL DEFAULT '',
    detail     TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);
-- table call_logs
CREATE TABLE "call_logs" (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id TEXT NOT NULL,
    record_type TEXT NOT NULL CHECK (record_type IN ('consumption', 'production', 'own')),
    attempt_no INTEGER,
    phase TEXT CHECK (phase IN ('queued', 'matching', 'requesting', 'retrying', 'responding', 'settling')),
    status INTEGER CHECK (status IS NULL OR (typeof(status) = 'integer' AND status IN (0, 1))),
    started_at INTEGER NOT NULL CHECK (typeof(started_at) = 'integer'),
    started_at_source TEXT NOT NULL CHECK (started_at_source IN ('captured', 'derived', 'unknown')),
    finished_at INTEGER CHECK (finished_at IS NULL OR typeof(finished_at) = 'integer'),
    endpoint_id INTEGER REFERENCES channel_endpoints(id) ON DELETE SET NULL,
    user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
    api_key_id INTEGER REFERENCES api_keys(id) ON DELETE SET NULL,
    virtual_model_id INTEGER REFERENCES virtual_models(id) ON DELETE SET NULL,
    physical_model_id INTEGER REFERENCES physical_models(id) ON DELETE SET NULL,
    prompt_tokens INTEGER NOT NULL DEFAULT 0 CHECK (typeof(prompt_tokens) = 'integer' AND prompt_tokens >= 0),
    completion_tokens INTEGER NOT NULL DEFAULT 0 CHECK (typeof(completion_tokens) = 'integer' AND completion_tokens >= 0),
    total_tokens INTEGER NOT NULL DEFAULT 0 CHECK (typeof(total_tokens) = 'integer' AND total_tokens >= 0),
    cached_tokens INTEGER NOT NULL DEFAULT 0 CHECK (typeof(cached_tokens) = 'integer' AND cached_tokens >= 0),
    list_micros INTEGER CHECK (list_micros IS NULL OR (typeof(list_micros) = 'integer' AND list_micros >= 0)),
    multiplier_ppm INTEGER NOT NULL DEFAULT 1000000 CHECK (typeof(multiplier_ppm) = 'integer' AND multiplier_ppm >= 0),
    quote_micros INTEGER NOT NULL DEFAULT 0 CHECK (typeof(quote_micros) = 'integer' AND quote_micros >= 0),
    latency_ms INTEGER CHECK (latency_ms IS NULL OR (typeof(latency_ms) = 'integer' AND latency_ms >= 0)),
    error_message TEXT,
    created_at INTEGER NOT NULL CHECK (typeof(created_at) = 'integer'),
    client_ip TEXT NOT NULL DEFAULT '',
    channel_id INTEGER REFERENCES channels(id) ON DELETE SET NULL,
    credential_id INTEGER REFERENCES channel_credentials(id) ON DELETE SET NULL,
    ttft_ms INTEGER CHECK (ttft_ms IS NULL OR (typeof(ttft_ms) = 'integer' AND ttft_ms >= 0)),
    duration_ms INTEGER CHECK (duration_ms IS NULL OR (typeof(duration_ms) = 'integer' AND duration_ms >= 0)),
    error_code TEXT,
    error_source TEXT,
    upstream_status INTEGER,
    usage_estimated INTEGER NOT NULL DEFAULT 0 CHECK (usage_estimated IN (0, 1)),
    user_agent TEXT,
    upstream_request_id TEXT,
    request_path TEXT,
    stream INTEGER,
    reasoning_effort TEXT,
    billing_mode TEXT NOT NULL DEFAULT 'per_token',
    upstream_detail TEXT,
    rate_input_micros INTEGER,
    rate_output_micros INTEGER,
    rate_cache_read_micros INTEGER,
    rate_cache_write_micros INTEGER,
    reasoning_tokens INTEGER,
    conversion_json TEXT,
    cache_write_tokens INTEGER NOT NULL DEFAULT 0 CHECK (typeof(cache_write_tokens) = 'integer' AND cache_write_tokens >= 0),
    cache_write_1h_tokens INTEGER NOT NULL DEFAULT 0 CHECK (typeof(cache_write_1h_tokens) = 'integer' AND cache_write_1h_tokens >= 0),
    payer_kind TEXT NOT NULL DEFAULT 'user' CHECK (payer_kind IN ('user', 'platform', 'none')),
    payee_kind TEXT NOT NULL DEFAULT 'platform' CHECK (payee_kind IN ('user', 'platform', 'none')),
    settlement_status TEXT NOT NULL DEFAULT 'unsettled'
        CHECK (settlement_status IN ('user_paid', 'partial_unbilled',
                                    'platform_paid', 'platform_supplied', 'zero_value', 'unsettled')),
    price_version_id INTEGER,
    http_status INTEGER,
    caller_user_id TEXT,
    caller_api_key_id INTEGER,
    vm_name_snapshot TEXT,
    pm_name_snapshot TEXT,
    channel_slug_snapshot TEXT,
    credential_label_snapshot TEXT, settlement_ref TEXT, upstream_path TEXT,
    -- WO-149 T4(业主令③):流量计量(字节) —— 上行 = 客户端请求体;下行 = 网关下发。
    upstream_bytes INTEGER NOT NULL DEFAULT 0 CHECK (typeof(upstream_bytes) = 'integer' AND upstream_bytes >= 0),
    downstream_bytes INTEGER NOT NULL DEFAULT 0 CHECK (typeof(downstream_bytes) = 'integer' AND downstream_bytes >= 0), credential_ownership TEXT NOT NULL DEFAULT 'other' CHECK (credential_ownership IN ('own', 'other')),
    UNIQUE (request_id, record_type, attempt_no),
    CHECK ((phase IS NOT NULL AND status IS NULL AND finished_at IS NULL)
        OR (phase IS NULL AND status IS NOT NULL AND finished_at IS NOT NULL)),
    CHECK ((record_type = 'consumption' AND attempt_no IS NOT NULL
                AND typeof(attempt_no) = 'integer' AND attempt_no = 0)
        OR (record_type = 'production' AND
            ((attempt_no IS NOT NULL AND typeof(attempt_no) = 'integer' AND attempt_no > 0)
             OR (attempt_no IS NULL AND phase IS NULL AND started_at_source <> 'captured')))
        OR (record_type = 'own' AND
            ((attempt_no IS NOT NULL AND typeof(attempt_no) = 'integer' AND attempt_no >= 0)
             OR (attempt_no IS NULL AND phase IS NULL AND started_at_source <> 'captured'))))
);
-- table call_matches
CREATE TABLE call_matches (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id        TEXT NOT NULL,
    attempt_no        INTEGER NOT NULL,
    virtual_model_id  INTEGER,
    physical_model_id INTEGER,
    channel_id        INTEGER,
    endpoint_id       INTEGER,
    credential_id     INTEGER,
    producer_user_id  TEXT,
    upstream_status   INTEGER,
    outcome           TEXT NOT NULL CHECK (outcome IN ('matched', 'failed')),
    failure_class     TEXT,
    error_detail      TEXT,
    started_at        INTEGER NOT NULL,
    elapsed_ms        INTEGER,
    created_at        INTEGER NOT NULL,
    UNIQUE(request_id, attempt_no)
);
-- table channel_credentials
CREATE TABLE "channel_credentials" (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    label      TEXT NOT NULL DEFAULT '',
    key_cipher BLOB NOT NULL,
    key_hint   TEXT NOT NULL DEFAULT '',
    is_active  INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER))
, kind TEXT NOT NULL DEFAULT 'apikey', oauth_provider_id TEXT, refresh_token_cipher BLOB, expires_at INTEGER, oauth_meta TEXT NOT NULL DEFAULT '{}', account_key TEXT NULL);
-- table channel_endpoints
CREATE TABLE "channel_endpoints" (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    base_url   TEXT NOT NULL,
    priority   INTEGER NOT NULL DEFAULT 100,
    is_active  INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)),
    updated_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)),
    protocols  TEXT NULL,
    built_in   INTEGER NOT NULL DEFAULT 0,
    UNIQUE(channel_id, base_url)
);
-- table channels
CREATE TABLE "channels" (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    slug            TEXT NOT NULL,
    user_agent      TEXT NOT NULL DEFAULT '',
    is_active       INTEGER NOT NULL DEFAULT 1,
    -- 元数据默认(API create 路径不显式携带;epoch 形态 DEFAULT,V2 口径一致)
    created_at      INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)),
    updated_at      INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)),
    attempt_policy_id INTEGER NULL
    REFERENCES routing_policies(id) ON DELETE SET NULL, protocols TEXT NOT NULL DEFAULT '[]', user_agent_strategy TEXT NOT NULL DEFAULT 'built_in' CHECK (user_agent_strategy IN ('built_in', 'passthrough', 'gateway_default', 'custom')));
-- table client_whitelist
CREATE TABLE client_whitelist (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    display_name TEXT NOT NULL,
    ua_pattern TEXT NOT NULL,
    priority INTEGER NOT NULL DEFAULT 100,
    is_active INTEGER NOT NULL DEFAULT 1,
    color TEXT NULL,
    builtin INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (1, 'claudecode', 'Claude Code', 'contains:claude-code|claude-cli|claudecode', 100, 1, NULL, 1, 1795337123);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (2, 'roocode', 'RooCode', 'contains:roo-cline|roo-code|roocode/', 100, 1, NULL, 1, 1795337124);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (3, 'kilocode', 'Kilo Code', 'contains:kilo-code|kilocode/', 100, 1, NULL, 1, 1795337125);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (4, 'cline', 'Cline', 'contains:cline/', 100, 1, NULL, 1, 1795337126);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (5, 'geminicli', 'Gemini CLI', 'contains:gemini-cli|geminicli', 100, 1, NULL, 1, 1795337127);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (6, 'cursor', 'Cursor', 'prefix:cursor/|cursor-agent', 100, 1, NULL, 1, 1795337128);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (7, 'windsurf', 'Windsurf', 'prefix:windsurf/|codeium/', 100, 1, NULL, 1, 1795337129);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (8, 'opencode', 'opencode', 'contains:opencode', 100, 1, NULL, 1, 1795337130);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (9, 'qoder', 'Qoder', 'prefix:qoder/', 100, 1, NULL, 1, 1795337131);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (10, 'openclaw', 'OpenClaw (MoltBot/ClawdBot)', 'contains:openclaw', 100, 1, NULL, 1, 1795337132);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (11, 'trae', 'TRAE', 'contains:trae', 100, 1, NULL, 1, 1795337133);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (12, 'cherrystudio', 'Cherry Studio', 'contains:cherrystudio', 100, 1, NULL, 1, 1795337134);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (13, 'openwebui', 'OpenWebUI', 'contains:open-webui|open webui|openwebui/', 100, 1, NULL, 1, 1795337135);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (14, 'dify', 'Dify', 'contains:dify', 100, 1, NULL, 1, 1795337136);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (15, 'sillytavern', 'SillyTavern', 'contains:sillytavern', 100, 1, NULL, 1, 1795337137);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (16, 'langchain', 'LangChain', 'contains:langchain', 100, 1, NULL, 1, 1795337138);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (17, 'poe', 'Poe', 'prefix:poe/', 100, 1, NULL, 1, 1795337139);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (18, 'copilot', 'Microsoft Copilot', 'contains:copilot', 100, 1, NULL, 1, 1795337140);
INSERT INTO client_whitelist (id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) VALUES (19, 'zai', 'Z.ai', 'contains:zcode|zai/', 100, 1, NULL, 1, 1795337141);
-- client_whitelist: 19 rows
-- table debug_captures
-- WO-164(令③):调试模式原始报文留存(独立 writer;gzip body;仅 Admin 可读)。
-- 条数上限 N=500、单条 8MB、总量 512MB 由应用层淘汰,表结构只存事实。
CREATE TABLE debug_captures (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id         TEXT NOT NULL UNIQUE,
    created_at         INTEGER NOT NULL,
    method             TEXT NOT NULL DEFAULT '',
    path               TEXT NOT NULL DEFAULT '',
    request_headers    TEXT NOT NULL DEFAULT '{}',
    request_body       BLOB,
    request_truncated  INTEGER NOT NULL DEFAULT 0 CHECK (request_truncated IN (0,1)),
    upstream_body      BLOB,
    upstream_truncated INTEGER NOT NULL DEFAULT 0 CHECK (upstream_truncated IN (0,1)),
    upstream_status    INTEGER,
    response_headers   TEXT NOT NULL DEFAULT '{}',
    response_body      BLOB,
    response_truncated INTEGER NOT NULL DEFAULT 0 CHECK (response_truncated IN (0,1)),
    body_bytes         INTEGER NOT NULL DEFAULT 0
);
-- table disputes
CREATE TABLE disputes (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    dispute_no        TEXT NOT NULL UNIQUE,
    consumer_user_id  TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    txn_id            INTEGER NOT NULL REFERENCES ledger_transactions(id) ON DELETE RESTRICT,
    amount_micros     INTEGER NOT NULL CHECK (amount_micros > 0),
    status            TEXT NOT NULL CHECK (status IN ('open','investigating','refunded','rejected','closed')),
    reason            TEXT NOT NULL DEFAULT '',
    resolution        TEXT NOT NULL DEFAULT '',
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);
-- table email_domain_rules
CREATE TABLE email_domain_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    display_name TEXT NOT NULL,
    match_pattern TEXT NOT NULL,
    priority INTEGER NOT NULL DEFAULT 0,
    is_active INTEGER NOT NULL DEFAULT 1,
    color TEXT NULL,
    builtin INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (1, 'google', 'Google', 'exact:gmail.com|googlemail.com', 100, 1, NULL, 1, 1795337123);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (2, 'microsoft', 'Microsoft', 'exact:outlook.com|hotmail.com|live.com|live.cn|msn.com', 101, 1, NULL, 1, 1795337124);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (3, 'apple', 'Apple', 'exact:icloud.com|me.com|mac.com', 102, 1, NULL, 1, 1795337125);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (4, 'tencent', 'Tencent', 'exact:qq.com|foxmail.com', 103, 1, NULL, 1, 1795337126);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (5, 'netease', 'NetEase', 'exact:163.com|126.com|netease.com|yeah.net', 104, 1, NULL, 1, 1795337127);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (6, 'sina', 'Sina', 'exact:sina.com|sina.cn', 105, 1, NULL, 1, 1795337128);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (7, 'sohu', 'Sohu', 'exact:sohu.com', 106, 1, NULL, 1, 1795337129);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (8, 'aliyun', 'Alibaba Cloud', 'exact:aliyun.com', 107, 1, NULL, 1, 1795337130);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (9, 'yahoo', 'Yahoo', 'exact:yahoo.com|yahoo.co.jp|yahoo.co.uk', 108, 1, NULL, 1, 1795337131);
INSERT INTO email_domain_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (10, 'proton', 'Proton', 'exact:proton.me|protonmail.com', 109, 1, NULL, 1, 1795337132);
-- email_domain_rules: 10 rows
-- table email_verifications
CREATE TABLE "email_verifications" (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    purpose    TEXT NOT NULL DEFAULT 'verify_email',
    expires_at INTEGER NOT NULL,
    used_at    INTEGER,
    created_at INTEGER NOT NULL,
    attempts   INTEGER NOT NULL DEFAULT 0,
    target     TEXT NOT NULL DEFAULT ''
);
-- table error_registry
CREATE TABLE "error_registry" (
    code TEXT PRIMARY KEY,
    http_status INTEGER CHECK (http_status IS NULL OR http_status BETWEEN 100 AND 599),
    http_status_alts TEXT,
    allowed_sources TEXT NOT NULL,
    message_template TEXT,
    passthrough_upstream INTEGER NOT NULL DEFAULT 1,
    is_protection INTEGER NOT NULL DEFAULT 0,
    is_active INTEGER NOT NULL DEFAULT 1,
    derivation TEXT NOT NULL,
    sites INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    CHECK (http_status IS NOT NULL OR derivation LIKE '%dynamic%'
        OR instr('+' || derivation || '+', '+stream+') > 0)
);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('analytics_disabled', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('balance_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('batch_invalid_id', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('batch_limit_exceeded', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('batch_op_rejected', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('builtin_endpoint_last_active', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('builtin_protected', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('catalog_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('channel_id_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('client_whitelist_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('concurrency_limit_exceeded', 429, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 1, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_batch_rejected', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_kind_not_allowed', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_not_set', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('cycle_not_offered', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('db_busy', 500, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('db_constraint', 500, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('db_unavailable', 500, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('driver_build_request', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('driver_unsupported', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('email_disabled', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('email_not_configured', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('email_send_failed', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('email_taken', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('email_verification_requires_email', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('endpoint_batch_rejected', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('endpoint_leg_unavailable', 409, '503', 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('idempotency_key_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('idempotency_key_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('ingress_line_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('initial_admin_required', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('insufficient_balance', 402, '400', 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('internal_error', 500, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'helper', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_account_key', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_allowed_source', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_amount', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_analytics_granularity', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_analytics_granularity_range', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_analytics_metric', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_api_key', 401, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'helper+none', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_api_key_prefix', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_brand_color', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_brand_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_client_whitelist_display', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_client_whitelist_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_email_domain_policy', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_error_message', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_failure_class', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_gemini_path', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_ingress_line', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_ingress_line_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_ingress_line_order', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_jwt_ttl', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_mail_locale', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_mail_outbox_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_mail_purpose', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 5, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_mail_sender', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 6, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_mail_template', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_mail_template_set', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_mail_theme', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_match_pattern', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_memo', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_model_tier', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_new_secret', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_oauth_config', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_oauth_provider', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_password', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_password_policy', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_payment_purpose', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_policy_kind', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_price', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_price_reference', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_price_source', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_pricing_mode', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_protocol', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_rate_limit', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_redeem_count', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_redeem_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_redeem_value', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_request', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_reserved_group', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_setting_range', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_site_avatar_url', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_stable_code', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_timeout_setting', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_trusted_proxy_cidr', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_ua_pattern', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_usage_group_by', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_usage_range', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_usage_source', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_usage_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_username', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_username_policy', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_vendor_rule_display', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_vendor_rule_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_verification_setting', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invite_already_used', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invite_disabled', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invite_exhausted', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invite_expired', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invite_invalid', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invite_self', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('last_routable_leg', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('mail_template_set_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('model_inactive', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('model_no_image_route', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('model_test_only', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('model_vendor_rule_builtin', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('model_vendor_rule_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('model_withdrawn', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('no_available_upstream', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('no_physical_models_routed', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'none+status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('oauth_level_gate_unsupported', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('oauth_provider_builtin_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('oauth_provider_incomplete', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('old_secret_mismatch', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_amount_out_of_range', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_disabled', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_fx_unconfigured', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_gateway_unavailable', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_invalid_provider', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 6, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_manual_confirm_required', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_notify_amount_mismatch', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_notify_bad_state', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_order_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 5, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_origin_unresolved', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_probe_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_provider_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_provider_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 7, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_provider_unavailable', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_payment_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_user_agent', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('tls_verify_unsupported', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('ua_strategy_unsupported', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_daily_limit_exceeded', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_order_limit_reached', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_order_not_cancellable', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_order_terminal_failure', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_reconcile_unavailable', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_rejected_by_gateway', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_response_unrecognized', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('payment_secret_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('physical_model_anchor_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('physical_model_name_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('physical_model_pricing_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('physical_model_protocol_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('physical_model_vendor_id_immutable', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('price_sync_failed', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('protocol_disabled', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 5, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('protocol_not_supported_by_model', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('protocol_not_supported_by_vendor', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('quota_exceeded', 429, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 1, 1, 'helper+status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('rate_limit_exceeded', 429, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 1, 1, 'helper+status_code', 6, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('redeem_inactive', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('redeem_invalid', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('redeem_used', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('reserved_group_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('reserved_name_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('route_duplicate', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('route_target_ambiguous', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('route_target_missing', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('routing_policy_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('secret_rotation_failed', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('secret_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 9, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('theme_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('too_many_ingress_lines', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_catalog_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'dynamic+field+status_code', 10, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_envelope_unrecognized', NULL, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'dynamic', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_parse', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_unavailable', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'helper', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('username_taken', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('virtual_model_name_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('alias_collision', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('catalog_import_failed', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('catalog_sync_failed', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_marketplace_meta', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_override_field', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('model_alias_unresolved', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('probe_no_endpoint', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('withdrawal_active_exists', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('withdrawal_already_decided', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('withdrawal_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_rejection_reason', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_withdrawal_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_direction', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_error', NULL, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'dynamic', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_catalog_view', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('instance_driver_unknown', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('instance_slug_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('instance_model_scope_violation', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('provider_instance_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_validation_failed', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_required', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_auth_method_unsupported', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_not_oauth', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_secret_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_oauth_denied', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_oauth_flow_expired', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_oauth_provider_mismatch', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_oauth_provider_unknown', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_oauth_refresh_rejected', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_oauth_refresh_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_oauth_sms_phone_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_oauth_state_invalid', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'status_code', 3, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('model_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'helper', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('driver_unavailable', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('invalid_instance_config', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('upstream_transport', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'field+status_code', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('instance_driver_immutable', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('instance_has_dependents', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('endpoints_conflict_base_url', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('endpoints_update_unsupported', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('instance_base_url_required', 422, '400', 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_field_unknown', 400, NULL, 'client', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_field_required', 400, NULL, 'client', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('credential_field_invalid', 400, NULL, 'client', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('topup_disabled', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('withdraw_disabled', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('instance_credentials_disabled', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 0, 0, 1, 'status_code', 1, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('free_multiplier_must_be_zero', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, 1795337122);
INSERT INTO error_registry (code, http_status, http_status_alts, allowed_sources, message_template, passthrough_upstream, is_protection, is_active, derivation, sites, created_at) VALUES ('driver_website_invalid', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, 1795337122);
-- error_registry: 224 rows
-- table error_rules
CREATE TABLE error_rules (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    name          TEXT NOT NULL DEFAULT '',
    priority      INTEGER NOT NULL DEFAULT 100,
    match_status  INTEGER NULL,
    match_code    TEXT NULL,
    match_keyword TEXT NULL,
    failure_class TEXT NOT NULL,
    is_active     INTEGER NOT NULL DEFAULT 1,
    hit_count     INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
, stable_code TEXT NULL, message_override TEXT NULL, client_visible INTEGER NULL);
-- table idempotency_keys
CREATE TABLE idempotency_keys (
    id INTEGER PRIMARY KEY,
    user_id TEXT NOT NULL,
    -- 调用面作用域(subscribe_plan | wallet_adjust);键唯一性三元组之一
    scope TEXT NOT NULL,
    key TEXT NOT NULL,
    -- 请求指纹 = SHA-256(method + path + 规范化请求体)
    fingerprint TEXT NOT NULL,
    response_status INTEGER,
    response_body TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE(user_id, scope, key)
);
-- table ingress_lines
CREATE TABLE ingress_lines (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- 仅 origin(`http(s)://host[:port]`,零路径零空白;校验单源 `db::ingress_lines`)
    origin TEXT NOT NULL UNIQUE,
    -- 0 = 停用:不进 `/public/config`,用户在 `/keys` 看不到也测不到
    is_enabled INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    note TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
, name TEXT NOT NULL DEFAULT '', position INTEGER NOT NULL DEFAULT 0);
-- table invite_codes
CREATE TABLE invite_codes (
    id INTEGER PRIMARY KEY,
    -- Crockford Base32 归一形态(shared::crockford 单源;20 符 = 100 bit 熵)
    code TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL DEFAULT '',
    -- NULL = 平台官方码;非空 = 个人码(铸造者)
    inviter_user_id TEXT,
    -- 0 = 不限;>0 = 最多核销次数
    max_uses INTEGER NOT NULL DEFAULT 1,
    used_count INTEGER NOT NULL DEFAULT 0,
    -- epoch 秒;NULL = 永不过期
    expires_at INTEGER,
    is_enabled INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    created_at INTEGER NOT NULL
);
-- table invite_relations
CREATE TABLE invite_relations (
    id INTEGER PRIMARY KEY,
    code_id INTEGER REFERENCES invite_codes(id) ON DELETE SET NULL,
    inviter_user_id TEXT,
    invitee_user_id TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);
-- table ledger_accounts
CREATE TABLE ledger_accounts (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    code                  TEXT NOT NULL,
    name                  TEXT NOT NULL,
    account_type          TEXT NOT NULL CHECK (account_type IN ('asset','liability','equity','revenue','expense')),
    owner_kind            TEXT NOT NULL CHECK (owner_kind IN ('platform','user')),
    owner_id              TEXT,
    currency              TEXT NOT NULL DEFAULT 'usd' CHECK (currency IN ('usd','cny')),
    allow_negative        INTEGER NOT NULL DEFAULT 0 CHECK (allow_negative IN (0,1)),
    negative_limit_micros INTEGER NOT NULL DEFAULT 0 CHECK (negative_limit_micros >= 0),
    status                TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','frozen','closed')),
    created_at            INTEGER NOT NULL,
    CHECK ((owner_kind = 'platform' AND owner_id IS NULL)
        OR (owner_kind = 'user' AND owner_id IS NOT NULL)),
    CHECK (allow_negative = 0 OR negative_limit_micros > 0)
);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (1, 'PLATFORM_CLEARING', 'Platform clearing', 'asset', 'platform', NULL, 'usd', 1, 10000000000, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (2, 'PLATFORM_PSP_RECEIVABLE', 'Platform PSP receivable', 'asset', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (3, 'PSP_CLEARING', 'PSP clearing', 'asset', 'platform', NULL, 'usd', 1, 10000000000, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (4, 'PLATFORM_REVENUE', 'Platform revenue', 'revenue', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (5, 'PLATFORM_COST', 'Platform producer cost', 'expense', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (6, 'PLATFORM_FEE', 'Platform fee revenue', 'revenue', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (7, 'PLATFORM_PAYABLE_PRODUCER', 'Platform payable producer', 'liability', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (8, 'PLATFORM_SUSPENSE', 'Platform suspense', 'liability', 'platform', NULL, 'usd', 1, 1000000000, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (9, 'PLATFORM_EQUITY', 'Platform equity', 'equity', 'platform', NULL, 'usd', 1, 1000000000000000, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (10, 'PLATFORM_WITHDRAW_PAYABLE', 'Platform withdrawal payable', 'liability', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (11, 'PLATFORM_SUBSIDY', 'Platform subsidy', 'expense', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (12, 'PLATFORM_RECEIVABLE', 'Platform receivable', 'asset', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (13, 'PLATFORM_OWNED_SUPPLY', 'Platform owned supply', 'revenue', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
INSERT INTO ledger_accounts (id, code, name, account_type, owner_kind, owner_id, currency, allow_negative, negative_limit_micros, status, created_at) VALUES (14, 'PLATFORM_REDEEM_ESCROW', 'Platform redeem-code escrow', 'liability', 'platform', NULL, 'usd', 0, 0, 'active', 1795337121);
-- ledger_accounts: 14 rows
-- table ledger_balances
CREATE TABLE ledger_balances (
    account_id          INTEGER PRIMARY KEY REFERENCES ledger_accounts(id),
    debit_total_micros  INTEGER NOT NULL DEFAULT 0,
    credit_total_micros INTEGER NOT NULL DEFAULT 0,
    balance_micros      INTEGER NOT NULL DEFAULT 0,
    available_micros    INTEGER NOT NULL DEFAULT 0,
    pending_micros      INTEGER NOT NULL DEFAULT 0,
    version             INTEGER NOT NULL DEFAULT 0,
    updated_at          INTEGER NOT NULL
);
INSERT INTO ledger_balances (account_id, debit_total_micros, credit_total_micros, balance_micros, available_micros, pending_micros, version, updated_at) VALUES (9, 0, 0, 0, 0, 0, 1, 1795337122);
-- ledger_balances: 1 rows
-- table ledger_entries
CREATE TABLE ledger_entries (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    txn_id        INTEGER NOT NULL REFERENCES ledger_transactions(id),
    account_id    INTEGER NOT NULL REFERENCES ledger_accounts(id),
    direction     TEXT NOT NULL CHECK (direction IN ('debit','credit')),
    amount_micros INTEGER NOT NULL CHECK (amount_micros > 0),
    currency      TEXT NOT NULL,
    created_at    INTEGER NOT NULL
);
-- table ledger_transactions
CREATE TABLE ledger_transactions (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    txn_no          TEXT NOT NULL UNIQUE,
    txn_type        TEXT NOT NULL CHECK (txn_type IN (
                        'topup','withdraw','usage_charge','producer_income',
                        'settlement','refund','reversal','adjustment','fee')),
    status          TEXT NOT NULL CHECK (status IN ('pending','posted','reversed','failed')),
    currency        TEXT NOT NULL,
    idempotency_key TEXT UNIQUE,
    ref_type        TEXT NOT NULL,
    ref_id          TEXT NOT NULL,
    reversal_of     INTEGER REFERENCES ledger_transactions(id),
    metadata        TEXT NOT NULL DEFAULT '{}',
    created_at      INTEGER NOT NULL,
    posted_at       INTEGER,
    CHECK (status <> 'posted' OR posted_at IS NOT NULL)
);
-- table login_throttle
CREATE TABLE login_throttle (
    username_hash TEXT NOT NULL,
    ip_hash       TEXT NOT NULL,
    fail_count    INTEGER NOT NULL DEFAULT 0,
    last_fail_at  INTEGER NOT NULL,
    PRIMARY KEY (username_hash, ip_hash)
);
-- table mail_outbox
CREATE TABLE mail_outbox (
    id              TEXT PRIMARY KEY,
    payload         BLOB NOT NULL,
    status          TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','sent','dead')),
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL,
    last_error      TEXT,
    created_at      INTEGER NOT NULL,
    sent_at         INTEGER
, to_addr TEXT NULL, from_addr TEXT NULL);
-- table mail_senders
CREATE TABLE "mail_senders" (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    label           TEXT    NOT NULL,
    host            TEXT    NOT NULL,
    port            INTEGER NOT NULL DEFAULT 587,
    username        TEXT    NOT NULL,
    password_cipher BLOB    NOT NULL,
    from_address    TEXT    NOT NULL,
    tls             TEXT    NOT NULL DEFAULT 'starttls'
                    CHECK (tls IN ('none','starttls','tls')),
    is_enabled      INTEGER NOT NULL DEFAULT 1,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);
-- table mail_template_bindings
CREATE TABLE mail_template_bindings (
    -- register | rebind_email | password_reset(与 CodePurpose as_str 同域)
    purpose       TEXT PRIMARY KEY CHECK (purpose IN ('register', 'rebind_email', 'password_reset')),
    set_id        INTEGER REFERENCES mail_template_sets(id) ON DELETE CASCADE,
    -- classic | minimal | bold(与 BUILTIN_THEMES id 同域)
    builtin_theme TEXT,
    CHECK ((set_id IS NULL) + (builtin_theme IS NULL) = 1)
);
-- table mail_template_sets
CREATE TABLE "mail_template_sets" (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    description TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
INSERT INTO mail_template_sets (id, name, description, created_at, updated_at) VALUES (1, 'classic', 'built-in theme ''classic'' (seeded as data)', 1795337123, 1795337123);
INSERT INTO mail_template_sets (id, name, description, created_at, updated_at) VALUES (2, 'minimal', 'built-in theme ''minimal'' (seeded as data)', 1795337123, 1795337123);
INSERT INTO mail_template_sets (id, name, description, created_at, updated_at) VALUES (3, 'bold', 'built-in theme ''bold'' (seeded as data)', 1795337123, 1795337123);
-- mail_template_sets: 3 rows
-- table mail_templates
CREATE TABLE mail_templates (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    set_id  INTEGER NOT NULL REFERENCES mail_template_sets(id) ON DELETE CASCADE,
    -- register | rebind_email | password_reset(与 CodePurpose as_str 同域)
    purpose TEXT NOT NULL CHECK (purpose IN ('register', 'rebind_email', 'password_reset')),
    -- zh | en(与 Locale as_code 同域)
    locale  TEXT NOT NULL CHECK (locale IN ('zh', 'en')),
    -- 主题模板({brand} 占位 + minijinja 变量);NULL = 回落内置
    subject TEXT,
    -- 完整 HTML 文档(绕过内置 base 布局);NULL = 回落内置
    html    TEXT,
    -- 完整文本正文;NULL = 回落内置
    txt     TEXT,
    UNIQUE (set_id, purpose, locale)
);
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (1, 1, 'register', 'zh', '【{{ brand }}】邮箱验证码', '{#- 邮件基座布局(PORTAL_V3 D3;ZENITH_V1 D14 专业化):600px 表格布局 +
    内联 CSS + MSO 条件注释(Outlook 桌面端 600px 容器/圆角降级)+
    supported-color-schemes 双写 + preheader 补白 + 动态版权年份。
    变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#f4f5f7; -webkit-text-size-adjust:100%;" bgcolor="#f4f5f7">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#f4f5f7" style="background-color:#f4f5f7; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌头 -->
        <tr>
          <td style="padding:0 0 24px 0; text-align:center;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:20px; font-weight:700; color:#111827; letter-spacing:0.5px;">{{ brand }}</span>
          </td>
        </tr>
        <!-- 主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:12px; border:1px solid #e5e7eb; padding:40px 48px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:20px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# 注册邮箱验证 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在验证 {{ brand }} 账号的邮箱地址，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:32px; font-weight:700; letter-spacing:10px; color:#111827; background-color:#f3f4f6; border:1px solid #e5e7eb; border-radius:8px; padding:16px 32px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，您的账号不会受到任何影响。</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:24px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '您好{{ username_suffix }}，

您正在验证 {{ brand }} 账号的邮箱地址，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (2, 1, 'register', 'en', 'Your {{ brand }} verification code', '{#- 邮件基座布局(PORTAL_V3 D3;ZENITH_V1 D14 专业化):600px 表格布局 +
    内联 CSS + MSO 条件注释(Outlook 桌面端 600px 容器/圆角降级)+
    supported-color-schemes 双写 + preheader 补白 + 动态版权年份。
    变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#f4f5f7; -webkit-text-size-adjust:100%;" bgcolor="#f4f5f7">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#f4f5f7" style="background-color:#f4f5f7; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌头 -->
        <tr>
          <td style="padding:0 0 24px 0; text-align:center;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:20px; font-weight:700; color:#111827; letter-spacing:0.5px;">{{ brand }}</span>
          </td>
        </tr>
        <!-- 主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:12px; border:1px solid #e5e7eb; padding:40px 48px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:20px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# Email verification · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are verifying the email address of your {{ brand }} account. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:32px; font-weight:700; letter-spacing:10px; color:#111827; background-color:#f3f4f6; border:1px solid #e5e7eb; border-radius:8px; padding:16px 32px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email.</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:24px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', 'Hello{{ username_suffix }},

You are verifying the email address of your {{ brand }} account. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email.
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (3, 1, 'rebind_email', 'zh', '【{{ brand }}】换绑邮箱验证码', '{#- 邮件基座布局(PORTAL_V3 D3;ZENITH_V1 D14 专业化):600px 表格布局 +
    内联 CSS + MSO 条件注释(Outlook 桌面端 600px 容器/圆角降级)+
    supported-color-schemes 双写 + preheader 补白 + 动态版权年份。
    变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#f4f5f7; -webkit-text-size-adjust:100%;" bgcolor="#f4f5f7">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#f4f5f7" style="background-color:#f4f5f7; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌头 -->
        <tr>
          <td style="padding:0 0 24px 0; text-align:center;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:20px; font-weight:700; color:#111827; letter-spacing:0.5px;">{{ brand }}</span>
          </td>
        </tr>
        <!-- 主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:12px; border:1px solid #e5e7eb; padding:40px 48px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:20px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# 换绑邮箱 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在将 {{ brand }} 账号的绑定邮箱变更为本地址，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:32px; font-weight:700; letter-spacing:10px; color:#111827; background-color:#f3f4f6; border:1px solid #e5e7eb; border-radius:8px; padding:16px 32px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，当前绑定不受影响。</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:24px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '您好{{ username_suffix }}，

您正在将 {{ brand }} 账号的绑定邮箱变更为本地址，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，当前绑定不受影响。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (4, 1, 'rebind_email', 'en', 'Your {{ brand }} email change code', '{#- 邮件基座布局(PORTAL_V3 D3;ZENITH_V1 D14 专业化):600px 表格布局 +
    内联 CSS + MSO 条件注释(Outlook 桌面端 600px 容器/圆角降级)+
    supported-color-schemes 双写 + preheader 补白 + 动态版权年份。
    变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#f4f5f7; -webkit-text-size-adjust:100%;" bgcolor="#f4f5f7">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#f4f5f7" style="background-color:#f4f5f7; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌头 -->
        <tr>
          <td style="padding:0 0 24px 0; text-align:center;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:20px; font-weight:700; color:#111827; letter-spacing:0.5px;">{{ brand }}</span>
          </td>
        </tr>
        <!-- 主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:12px; border:1px solid #e5e7eb; padding:40px 48px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:20px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# Email change · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are changing the email address of your {{ brand }} account to this address. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:32px; font-weight:700; letter-spacing:10px; color:#111827; background-color:#f3f4f6; border:1px solid #e5e7eb; border-radius:8px; padding:16px 32px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email and your current email stays unchanged.</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:24px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', 'Hello{{ username_suffix }},

You are changing the email address of your {{ brand }} account to this address. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email and your current email stays unchanged.
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (5, 1, 'password_reset', 'zh', '【{{ brand }}】重置密码验证码', '{#- 邮件基座布局(PORTAL_V3 D3;ZENITH_V1 D14 专业化):600px 表格布局 +
    内联 CSS + MSO 条件注释(Outlook 桌面端 600px 容器/圆角降级)+
    supported-color-schemes 双写 + preheader 补白 + 动态版权年份。
    变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#f4f5f7; -webkit-text-size-adjust:100%;" bgcolor="#f4f5f7">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#f4f5f7" style="background-color:#f4f5f7; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌头 -->
        <tr>
          <td style="padding:0 0 24px 0; text-align:center;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:20px; font-weight:700; color:#111827; letter-spacing:0.5px;">{{ brand }}</span>
          </td>
        </tr>
        <!-- 主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:12px; border:1px solid #e5e7eb; padding:40px 48px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:20px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# 忘记密码重置 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在重置 {{ brand }} 账号的登录密码，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:32px; font-weight:700; letter-spacing:10px; color:#111827; background-color:#f3f4f6; border:1px solid #e5e7eb; border-radius:8px; padding:16px 32px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。重置成功后所有已登录会话将失效。如果这不是您本人的操作，请忽略本邮件。</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:24px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '您好{{ username_suffix }}，

您正在重置 {{ brand }} 账号的登录密码，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。重置成功后所有已登录会话将失效。如果这不是您本人的操作，请忽略本邮件。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (6, 1, 'password_reset', 'en', 'Your {{ brand }} password reset code', '{#- 邮件基座布局(PORTAL_V3 D3;ZENITH_V1 D14 专业化):600px 表格布局 +
    内联 CSS + MSO 条件注释(Outlook 桌面端 600px 容器/圆角降级)+
    supported-color-schemes 双写 + preheader 补白 + 动态版权年份。
    变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#f4f5f7; -webkit-text-size-adjust:100%;" bgcolor="#f4f5f7">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#f4f5f7" style="background-color:#f4f5f7; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌头 -->
        <tr>
          <td style="padding:0 0 24px 0; text-align:center;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:20px; font-weight:700; color:#111827; letter-spacing:0.5px;">{{ brand }}</span>
          </td>
        </tr>
        <!-- 主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:12px; border:1px solid #e5e7eb; padding:40px 48px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:20px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# Password reset · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are resetting the password of your {{ brand }} account. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:32px; font-weight:700; letter-spacing:10px; color:#111827; background-color:#f3f4f6; border:1px solid #e5e7eb; border-radius:8px; padding:16px 32px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. After a successful reset all signed-in sessions will be signed out. If you did not request this, you can safely ignore this email.</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:24px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', 'Hello{{ username_suffix }},

You are resetting the password of your {{ brand }} account. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. After a successful reset all signed-in sessions will be signed out. If you did not request this, you can safely ignore this email.
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (7, 2, 'register', 'zh', '【{{ brand }}】邮箱验证码', '{#- minimal 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):无卡片极简风
    —— 纯白背景、左对齐品牌字标、细线分隔、无底色页;600px 表格布局 +
    内联 CSS + MSO 条件注释 + supported-color-schemes 双写 + preheader 补白 +
    动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#ffffff; -webkit-text-size-adjust:100%;" bgcolor="#ffffff">
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#ffffff" style="background-color:#ffffff; padding:40px 24px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌字标(左对齐,字距放宽) -->
        <tr>
          <td style="padding:0 0 8px 0;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:15px; font-weight:600; color:#111827; letter-spacing:0.14em; text-transform:uppercase;">{{ brand }}</span>
          </td>
        </tr>
        <tr><td style="padding:0 0 24px 0; border-bottom:1px solid #e5e7eb; font-size:0; line-height:0;">&nbsp;</td></tr>
        <!-- 正文(无卡片,直接排版) -->
        <tr>
          <td style="padding:28px 0 8px 0; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:18px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# 注册邮箱验证 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在验证 {{ brand }} 账号的邮箱地址，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:700; letter-spacing:12px; color:#111827; border-top:1px solid #d1d5db; border-bottom:1px solid #d1d5db; border-radius:0; padding:16px 12px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，您的账号不会受到任何影响。</p>

          </td>
        </tr>
        <!-- 页脚(极简单行) -->
        <tr>
          <td style="padding:32px 0 0 0; border-top:1px solid #f3f4f6; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0;">{{ footer_note }} &copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '您好{{ username_suffix }}，

您正在验证 {{ brand }} 账号的邮箱地址，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (8, 2, 'register', 'en', 'Your {{ brand }} verification code', '{#- minimal 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):无卡片极简风
    —— 纯白背景、左对齐品牌字标、细线分隔、无底色页;600px 表格布局 +
    内联 CSS + MSO 条件注释 + supported-color-schemes 双写 + preheader 补白 +
    动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#ffffff; -webkit-text-size-adjust:100%;" bgcolor="#ffffff">
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#ffffff" style="background-color:#ffffff; padding:40px 24px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌字标(左对齐,字距放宽) -->
        <tr>
          <td style="padding:0 0 8px 0;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:15px; font-weight:600; color:#111827; letter-spacing:0.14em; text-transform:uppercase;">{{ brand }}</span>
          </td>
        </tr>
        <tr><td style="padding:0 0 24px 0; border-bottom:1px solid #e5e7eb; font-size:0; line-height:0;">&nbsp;</td></tr>
        <!-- 正文(无卡片,直接排版) -->
        <tr>
          <td style="padding:28px 0 8px 0; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:18px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# Email verification · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are verifying the email address of your {{ brand }} account. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:700; letter-spacing:12px; color:#111827; border-top:1px solid #d1d5db; border-bottom:1px solid #d1d5db; border-radius:0; padding:16px 12px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email.</p>

          </td>
        </tr>
        <!-- 页脚(极简单行) -->
        <tr>
          <td style="padding:32px 0 0 0; border-top:1px solid #f3f4f6; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0;">{{ footer_note }} &copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', 'Hello{{ username_suffix }},

You are verifying the email address of your {{ brand }} account. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email.
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (9, 2, 'rebind_email', 'zh', '【{{ brand }}】换绑邮箱验证码', '{#- minimal 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):无卡片极简风
    —— 纯白背景、左对齐品牌字标、细线分隔、无底色页;600px 表格布局 +
    内联 CSS + MSO 条件注释 + supported-color-schemes 双写 + preheader 补白 +
    动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#ffffff; -webkit-text-size-adjust:100%;" bgcolor="#ffffff">
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#ffffff" style="background-color:#ffffff; padding:40px 24px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌字标(左对齐,字距放宽) -->
        <tr>
          <td style="padding:0 0 8px 0;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:15px; font-weight:600; color:#111827; letter-spacing:0.14em; text-transform:uppercase;">{{ brand }}</span>
          </td>
        </tr>
        <tr><td style="padding:0 0 24px 0; border-bottom:1px solid #e5e7eb; font-size:0; line-height:0;">&nbsp;</td></tr>
        <!-- 正文(无卡片,直接排版) -->
        <tr>
          <td style="padding:28px 0 8px 0; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:18px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# 换绑邮箱 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在将 {{ brand }} 账号的绑定邮箱变更为本地址，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:700; letter-spacing:12px; color:#111827; border-top:1px solid #d1d5db; border-bottom:1px solid #d1d5db; border-radius:0; padding:16px 12px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，当前绑定不受影响。</p>

          </td>
        </tr>
        <!-- 页脚(极简单行) -->
        <tr>
          <td style="padding:32px 0 0 0; border-top:1px solid #f3f4f6; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0;">{{ footer_note }} &copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '您好{{ username_suffix }}，

您正在将 {{ brand }} 账号的绑定邮箱变更为本地址，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，当前绑定不受影响。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (10, 2, 'rebind_email', 'en', 'Your {{ brand }} email change code', '{#- minimal 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):无卡片极简风
    —— 纯白背景、左对齐品牌字标、细线分隔、无底色页;600px 表格布局 +
    内联 CSS + MSO 条件注释 + supported-color-schemes 双写 + preheader 补白 +
    动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#ffffff; -webkit-text-size-adjust:100%;" bgcolor="#ffffff">
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#ffffff" style="background-color:#ffffff; padding:40px 24px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌字标(左对齐,字距放宽) -->
        <tr>
          <td style="padding:0 0 8px 0;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:15px; font-weight:600; color:#111827; letter-spacing:0.14em; text-transform:uppercase;">{{ brand }}</span>
          </td>
        </tr>
        <tr><td style="padding:0 0 24px 0; border-bottom:1px solid #e5e7eb; font-size:0; line-height:0;">&nbsp;</td></tr>
        <!-- 正文(无卡片,直接排版) -->
        <tr>
          <td style="padding:28px 0 8px 0; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:18px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# Email change · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are changing the email address of your {{ brand }} account to this address. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:700; letter-spacing:12px; color:#111827; border-top:1px solid #d1d5db; border-bottom:1px solid #d1d5db; border-radius:0; padding:16px 12px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email and your current email stays unchanged.</p>

          </td>
        </tr>
        <!-- 页脚(极简单行) -->
        <tr>
          <td style="padding:32px 0 0 0; border-top:1px solid #f3f4f6; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0;">{{ footer_note }} &copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', 'Hello{{ username_suffix }},

You are changing the email address of your {{ brand }} account to this address. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email and your current email stays unchanged.
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (11, 2, 'password_reset', 'zh', '【{{ brand }}】重置密码验证码', '{#- minimal 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):无卡片极简风
    —— 纯白背景、左对齐品牌字标、细线分隔、无底色页;600px 表格布局 +
    内联 CSS + MSO 条件注释 + supported-color-schemes 双写 + preheader 补白 +
    动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#ffffff; -webkit-text-size-adjust:100%;" bgcolor="#ffffff">
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#ffffff" style="background-color:#ffffff; padding:40px 24px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌字标(左对齐,字距放宽) -->
        <tr>
          <td style="padding:0 0 8px 0;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:15px; font-weight:600; color:#111827; letter-spacing:0.14em; text-transform:uppercase;">{{ brand }}</span>
          </td>
        </tr>
        <tr><td style="padding:0 0 24px 0; border-bottom:1px solid #e5e7eb; font-size:0; line-height:0;">&nbsp;</td></tr>
        <!-- 正文(无卡片,直接排版) -->
        <tr>
          <td style="padding:28px 0 8px 0; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:18px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# 忘记密码重置 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在重置 {{ brand }} 账号的登录密码，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:700; letter-spacing:12px; color:#111827; border-top:1px solid #d1d5db; border-bottom:1px solid #d1d5db; border-radius:0; padding:16px 12px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。重置成功后所有已登录会话将失效。如果这不是您本人的操作，请忽略本邮件。</p>

          </td>
        </tr>
        <!-- 页脚(极简单行) -->
        <tr>
          <td style="padding:32px 0 0 0; border-top:1px solid #f3f4f6; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0;">{{ footer_note }} &copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '您好{{ username_suffix }}，

您正在重置 {{ brand }} 账号的登录密码，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。重置成功后所有已登录会话将失效。如果这不是您本人的操作，请忽略本邮件。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (12, 2, 'password_reset', 'en', 'Your {{ brand }} password reset code', '{#- minimal 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):无卡片极简风
    —— 纯白背景、左对齐品牌字标、细线分隔、无底色页;600px 表格布局 +
    内联 CSS + MSO 条件注释 + supported-color-schemes 双写 + preheader 补白 +
    动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:#ffffff; -webkit-text-size-adjust:100%;" bgcolor="#ffffff">
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#ffffff" style="background-color:#ffffff; padding:40px 24px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 品牌字标(左对齐,字距放宽) -->
        <tr>
          <td style="padding:0 0 8px 0;">
            <span style="font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:15px; font-weight:600; color:#111827; letter-spacing:0.14em; text-transform:uppercase;">{{ brand }}</span>
          </td>
        </tr>
        <tr><td style="padding:0 0 24px 0; border-bottom:1px solid #e5e7eb; font-size:0; line-height:0;">&nbsp;</td></tr>
        <!-- 正文(无卡片,直接排版) -->
        <tr>
          <td style="padding:28px 0 8px 0; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            <h1 style="margin:0 0 16px 0; font-size:18px; font-weight:600; line-height:1.4; color:#111827;">{{ title }}</h1>
            {# Password reset · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are resetting the password of your {{ brand }} account. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:700; letter-spacing:12px; color:#111827; border-top:1px solid #d1d5db; border-bottom:1px solid #d1d5db; border-radius:0; padding:16px 12px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. After a successful reset all signed-in sessions will be signed out. If you did not request this, you can safely ignore this email.</p>

          </td>
        </tr>
        <!-- 页脚(极简单行) -->
        <tr>
          <td style="padding:32px 0 0 0; border-top:1px solid #f3f4f6; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:#9ca3af;">
            <p style="margin:0;">{{ footer_note }} &copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', 'Hello{{ username_suffix }},

You are resetting the password of your {{ brand }} account. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. After a successful reset all signed-in sessions will be signed out. If you did not request this, you can safely ignore this email.
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (13, 3, 'register', 'zh', '【{{ brand }}】邮箱验证码', '{#- bold 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):高对比商务风
    —— 深色页头色带 + 品牌强调色(RUTHENIUM D4/V90:强调位吃渲染上下文 brand_color 三支,随系统品牌色;中性灰阶仍为设计位);
    600px 表格布局 + 内联 CSS + MSO 条件注释 + supported-color-schemes 双写 +
    preheader 补白 + 动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:{{ brand_color_soft }}; -webkit-text-size-adjust:100%;" bgcolor="{{ brand_color_soft }}">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="{{ brand_color_soft }}" style="background-color:{{ brand_color_soft }}; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 深色页头色带:品牌名白字 + 标题 -->
        <tr>
          <td bgcolor="{{ brand_color }}" style="background-color:{{ brand_color }}; border-radius:12px 12px 0 0; padding:28px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif;">
            <p style="margin:0 0 6px 0; font-size:13px; font-weight:600; color:{{ brand_color_on }}; letter-spacing:0.12em; text-transform:uppercase;">{{ brand }}</p>
            <h1 style="margin:0; font-size:22px; font-weight:700; color:#ffffff;">{{ title }}</h1>
          </td>
        </tr>
        <!-- 白色主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:0 0 12px 12px; border:1px solid {{ brand_color_soft }}; border-top:none; padding:36px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            {# 注册邮箱验证 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在验证 {{ brand }} 账号的邮箱地址，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:800; letter-spacing:10px; color:{{ brand_color_on }}; background-color:{{ brand_color }}; border:1px solid {{ brand_color }}; border-radius:12px; padding:18px 36px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，您的账号不会受到任何影响。</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:20px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:{{ brand_color }};">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '{{ brand }} — 安全验证邮件
----------------------------------------
您好{{ username_suffix }}，

您正在验证 {{ brand }} 账号的邮箱地址，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (14, 3, 'register', 'en', 'Your {{ brand }} verification code', '{#- bold 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):高对比商务风
    —— 深色页头色带 + 品牌强调色(RUTHENIUM D4/V90:强调位吃渲染上下文 brand_color 三支,随系统品牌色;中性灰阶仍为设计位);
    600px 表格布局 + 内联 CSS + MSO 条件注释 + supported-color-schemes 双写 +
    preheader 补白 + 动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:{{ brand_color_soft }}; -webkit-text-size-adjust:100%;" bgcolor="{{ brand_color_soft }}">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="{{ brand_color_soft }}" style="background-color:{{ brand_color_soft }}; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 深色页头色带:品牌名白字 + 标题 -->
        <tr>
          <td bgcolor="{{ brand_color }}" style="background-color:{{ brand_color }}; border-radius:12px 12px 0 0; padding:28px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif;">
            <p style="margin:0 0 6px 0; font-size:13px; font-weight:600; color:{{ brand_color_on }}; letter-spacing:0.12em; text-transform:uppercase;">{{ brand }}</p>
            <h1 style="margin:0; font-size:22px; font-weight:700; color:#ffffff;">{{ title }}</h1>
          </td>
        </tr>
        <!-- 白色主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:0 0 12px 12px; border:1px solid {{ brand_color_soft }}; border-top:none; padding:36px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            {# Email verification · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are verifying the email address of your {{ brand }} account. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:800; letter-spacing:10px; color:{{ brand_color_on }}; background-color:{{ brand_color }}; border:1px solid {{ brand_color }}; border-radius:12px; padding:18px 36px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email.</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:20px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:{{ brand_color }};">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '{{ brand }} — 安全验证邮件
----------------------------------------
Hello{{ username_suffix }},

You are verifying the email address of your {{ brand }} account. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email.
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (15, 3, 'rebind_email', 'zh', '【{{ brand }}】换绑邮箱验证码', '{#- bold 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):高对比商务风
    —— 深色页头色带 + 品牌强调色(RUTHENIUM D4/V90:强调位吃渲染上下文 brand_color 三支,随系统品牌色;中性灰阶仍为设计位);
    600px 表格布局 + 内联 CSS + MSO 条件注释 + supported-color-schemes 双写 +
    preheader 补白 + 动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:{{ brand_color_soft }}; -webkit-text-size-adjust:100%;" bgcolor="{{ brand_color_soft }}">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="{{ brand_color_soft }}" style="background-color:{{ brand_color_soft }}; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 深色页头色带:品牌名白字 + 标题 -->
        <tr>
          <td bgcolor="{{ brand_color }}" style="background-color:{{ brand_color }}; border-radius:12px 12px 0 0; padding:28px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif;">
            <p style="margin:0 0 6px 0; font-size:13px; font-weight:600; color:{{ brand_color_on }}; letter-spacing:0.12em; text-transform:uppercase;">{{ brand }}</p>
            <h1 style="margin:0; font-size:22px; font-weight:700; color:#ffffff;">{{ title }}</h1>
          </td>
        </tr>
        <!-- 白色主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:0 0 12px 12px; border:1px solid {{ brand_color_soft }}; border-top:none; padding:36px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            {# 换绑邮箱 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在将 {{ brand }} 账号的绑定邮箱变更为本地址，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:800; letter-spacing:10px; color:{{ brand_color_on }}; background-color:{{ brand_color }}; border:1px solid {{ brand_color }}; border-radius:12px; padding:18px 36px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，当前绑定不受影响。</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:20px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:{{ brand_color }};">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '{{ brand }} — 安全验证邮件
----------------------------------------
您好{{ username_suffix }}，

您正在将 {{ brand }} 账号的绑定邮箱变更为本地址，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。如果这不是您本人的操作，请忽略本邮件，当前绑定不受影响。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (16, 3, 'rebind_email', 'en', 'Your {{ brand }} email change code', '{#- bold 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):高对比商务风
    —— 深色页头色带 + 品牌强调色(RUTHENIUM D4/V90:强调位吃渲染上下文 brand_color 三支,随系统品牌色;中性灰阶仍为设计位);
    600px 表格布局 + 内联 CSS + MSO 条件注释 + supported-color-schemes 双写 +
    preheader 补白 + 动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:{{ brand_color_soft }}; -webkit-text-size-adjust:100%;" bgcolor="{{ brand_color_soft }}">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="{{ brand_color_soft }}" style="background-color:{{ brand_color_soft }}; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 深色页头色带:品牌名白字 + 标题 -->
        <tr>
          <td bgcolor="{{ brand_color }}" style="background-color:{{ brand_color }}; border-radius:12px 12px 0 0; padding:28px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif;">
            <p style="margin:0 0 6px 0; font-size:13px; font-weight:600; color:{{ brand_color_on }}; letter-spacing:0.12em; text-transform:uppercase;">{{ brand }}</p>
            <h1 style="margin:0; font-size:22px; font-weight:700; color:#ffffff;">{{ title }}</h1>
          </td>
        </tr>
        <!-- 白色主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:0 0 12px 12px; border:1px solid {{ brand_color_soft }}; border-top:none; padding:36px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            {# Email change · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are changing the email address of your {{ brand }} account to this address. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:800; letter-spacing:10px; color:{{ brand_color_on }}; background-color:{{ brand_color }}; border:1px solid {{ brand_color }}; border-radius:12px; padding:18px 36px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email and your current email stays unchanged.</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:20px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:{{ brand_color }};">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '{{ brand }} — 安全验证邮件
----------------------------------------
Hello{{ username_suffix }},

You are changing the email address of your {{ brand }} account to this address. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. If you did not request this, you can safely ignore this email and your current email stays unchanged.
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (17, 3, 'password_reset', 'zh', '【{{ brand }}】重置密码验证码', '{#- bold 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):高对比商务风
    —— 深色页头色带 + 品牌强调色(RUTHENIUM D4/V90:强调位吃渲染上下文 brand_color 三支,随系统品牌色;中性灰阶仍为设计位);
    600px 表格布局 + 内联 CSS + MSO 条件注释 + supported-color-schemes 双写 +
    preheader 补白 + 动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:{{ brand_color_soft }}; -webkit-text-size-adjust:100%;" bgcolor="{{ brand_color_soft }}">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="{{ brand_color_soft }}" style="background-color:{{ brand_color_soft }}; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 深色页头色带:品牌名白字 + 标题 -->
        <tr>
          <td bgcolor="{{ brand_color }}" style="background-color:{{ brand_color }}; border-radius:12px 12px 0 0; padding:28px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif;">
            <p style="margin:0 0 6px 0; font-size:13px; font-weight:600; color:{{ brand_color_on }}; letter-spacing:0.12em; text-transform:uppercase;">{{ brand }}</p>
            <h1 style="margin:0; font-size:22px; font-weight:700; color:#ffffff;">{{ title }}</h1>
          </td>
        </tr>
        <!-- 白色主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:0 0 12px 12px; border:1px solid {{ brand_color_soft }}; border-top:none; padding:36px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            {# 忘记密码重置 · 中文 #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您好{{ username_suffix }}，</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">您正在重置 {{ brand }} 账号的登录密码，请使用以下验证码：</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:800; letter-spacing:10px; color:{{ brand_color_on }}; background-color:{{ brand_color }}; border:1px solid {{ brand_color }}; border-radius:12px; padding:18px 36px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">验证码 {{ ttl_minutes }} 分钟内有效。重置成功后所有已登录会话将失效。如果这不是您本人的操作，请忽略本邮件。</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:20px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:{{ brand_color }};">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '{{ brand }} — 安全验证邮件
----------------------------------------
您好{{ username_suffix }}，

您正在重置 {{ brand }} 账号的登录密码，验证码：{{ code }}

验证码 {{ ttl_minutes }} 分钟内有效。重置成功后所有已登录会话将失效。如果这不是您本人的操作，请忽略本邮件。
');
INSERT INTO mail_templates (id, set_id, purpose, locale, subject, html, txt) VALUES (18, 3, 'password_reset', 'en', 'Your {{ brand }} password reset code', '{#- bold 邮件基座布局(GRANITE_V1 D6;ZENITH_V1 D14 专业化):高对比商务风
    —— 深色页头色带 + 品牌强调色(RUTHENIUM D4/V90:强调位吃渲染上下文 brand_color 三支,随系统品牌色;中性灰阶仍为设计位);
    600px 表格布局 + 内联 CSS + MSO 条件注释 + supported-color-schemes 双写 +
    preheader 补白 + 动态版权年份。变量:title / body_html / footer_note / year -#}
<!DOCTYPE html>
<html lang="{{ lang }}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light only">
<meta name="supported-color-schemes" content="light">
<title>{{ title }}</title>
</head>
<body style="margin:0; padding:0; background-color:{{ brand_color_soft }}; -webkit-text-size-adjust:100%;" bgcolor="{{ brand_color_soft }}">
<!-- 预隐藏头部文本(Gmail/Outlook 摘要优化)+ 补白(防正文串入摘要) -->
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">{{ preview_text }}</div>
<div style="display:none; max-height:0; overflow:hidden; mso-hide:all;">&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="{{ brand_color_soft }}" style="background-color:{{ brand_color_soft }}; padding:32px 16px;">
  <tr>
    <td align="center">
      <!--[if mso]>
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td>
      <![endif]-->
      <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px; width:100%;">
        <!-- 深色页头色带:品牌名白字 + 标题 -->
        <tr>
          <td bgcolor="{{ brand_color }}" style="background-color:{{ brand_color }}; border-radius:12px 12px 0 0; padding:28px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif;">
            <p style="margin:0 0 6px 0; font-size:13px; font-weight:600; color:{{ brand_color_on }}; letter-spacing:0.12em; text-transform:uppercase;">{{ brand }}</p>
            <h1 style="margin:0; font-size:22px; font-weight:700; color:#ffffff;">{{ title }}</h1>
          </td>
        </tr>
        <!-- 白色主体卡片 -->
        <tr>
          <td bgcolor="#ffffff" style="background-color:#ffffff; border-radius:0 0 12px 12px; border:1px solid {{ brand_color_soft }}; border-top:none; padding:36px 40px; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; color:#111827;">
            {# Password reset · English #}
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">Hello{{ username_suffix }},</p>
<p style="margin:0 0 8px 0; font-size:14px; line-height:1.7; color:#374151;">You are resetting the password of your {{ brand }} account. Use the verification code below:</p>
<div style="margin:24px 0; text-align:center;">
  <span style="display:inline-block; font-size:34px; font-weight:800; letter-spacing:10px; color:{{ brand_color_on }}; background-color:{{ brand_color }}; border:1px solid {{ brand_color }}; border-radius:12px; padding:18px 36px; font-family:''Consolas'',''Courier New'',monospace;">{{ code }}</span>
</div>
<p style="margin:0; font-size:13px; line-height:1.7; color:#6b7280;">This code is valid for {{ ttl_minutes }} minutes. After a successful reset all signed-in sessions will be signed out. If you did not request this, you can safely ignore this email.</p>

          </td>
        </tr>
        <!-- 页脚 -->
        <tr>
          <td style="padding:20px 8px 0 8px; text-align:center; font-family:''Segoe UI'',Roboto,Helvetica,Arial,sans-serif; font-size:12px; line-height:1.6; color:{{ brand_color }};">
            <p style="margin:0 0 4px 0;">{{ footer_note }}</p>
            <p style="margin:0;">&copy; {{ year }} {{ brand }}</p>
          </td>
        </tr>
      </table>
      <!--[if mso]>
      </td></tr></table>
      <![endif]-->
    </td>
  </tr>
</table>
</body>
</html>
', '{{ brand }} — 安全验证邮件
----------------------------------------
Hello{{ username_suffix }},

You are resetting the password of your {{ brand }} account. Verification code: {{ code }}

This code is valid for {{ ttl_minutes }} minutes. After a successful reset all signed-in sessions will be signed out. If you did not request this, you can safely ignore this email.
');
-- mail_templates: 18 rows
-- table model_catalog_entries
CREATE TABLE model_catalog_entries (
    normalized_id      TEXT PRIMARY KEY,
    canonical_id       TEXT,
    vendor_key         TEXT NOT NULL,
    family_key         TEXT,
    display_name       TEXT NOT NULL,
    context_window     INTEGER CHECK (context_window IS NULL OR context_window > 0),
    max_output_tokens  INTEGER CHECK (max_output_tokens IS NULL OR max_output_tokens > 0),
    input_modalities   TEXT,
    output_modalities  TEXT,
    reasoning          INTEGER CHECK (reasoning IS NULL OR reasoning IN (0, 1)),
    reasoning_efforts  TEXT,
    release_date       TEXT,
    deprecated         INTEGER NOT NULL DEFAULT 0 CHECK (deprecated IN (0, 1)),
    source             TEXT NOT NULL,
    source_ref         TEXT,
    source_priority    INTEGER NOT NULL DEFAULT 0,
    confidence         INTEGER NOT NULL DEFAULT 50 CHECK (confidence BETWEEN 0 AND 100),
    fetched_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL
, ref_input_price INTEGER, ref_output_price INTEGER, ref_cache_read_price INTEGER, ref_cache_write_price INTEGER);
-- table model_catalog_overrides
CREATE TABLE model_catalog_overrides (
    normalized_id TEXT NOT NULL,
    field         TEXT NOT NULL,
    value_json    TEXT NOT NULL,
    locked        INTEGER NOT NULL DEFAULT 1 CHECK (locked IN (0, 1)),
    updated_by    TEXT,
    updated_at    INTEGER NOT NULL,
    PRIMARY KEY (normalized_id, field)
);
-- table model_catalog_snapshots
CREATE TABLE model_catalog_snapshots (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    source      TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    entry_count INTEGER NOT NULL,
    payload     TEXT NOT NULL
);
-- table model_catalog_sources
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
-- 单源(models.dev)+ 内置预设 + 提供商手工导入;其余外部价格源已移除。
INSERT INTO model_catalog_sources (kind, enabled, url, priority, unit, parser, last_run_at, last_error, etag, last_modified) VALUES ('models_dev', 1, 'https://models.dev/api.json', 100, 'per_token', 'models_dev', NULL, NULL, NULL, NULL);
INSERT INTO model_catalog_sources (kind, enabled, url, priority, unit, parser, last_run_at, last_error, etag, last_modified) VALUES ('preset', 1, 'builtin://model-presets.json', 120, 'per_million', 'preset', NULL, NULL, NULL, NULL);
INSERT INTO model_catalog_sources (kind, enabled, url, priority, unit, parser, last_run_at, last_error, etag, last_modified) VALUES ('provider_models', 1, 'channel:///models', 50, 'per_token', 'provider_models', NULL, NULL, NULL, NULL);
-- model_catalog_sources: 3 rows
-- table model_vendor_rules
CREATE TABLE model_vendor_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    display_name TEXT NOT NULL,
    match_pattern TEXT NOT NULL,
    priority INTEGER NOT NULL DEFAULT 0,
    is_active INTEGER NOT NULL DEFAULT 1,
    color TEXT NULL,
    builtin INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (1, 'dolphin', 'Dolphin (dphnAI)', 'starts:dolphin', 100, 1, NULL, 1, 1795337123);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (2, 'nousresearch', 'NousResearch (Hermes)', 'starts:hermes|nous-', 100, 1, NULL, 1, 1795337124);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (3, 'openchat', 'OpenChat', 'starts:openchat', 100, 1, NULL, 1, 1795337125);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (4, 'openai', 'OpenAI (ChatGPT)', 'starts:openai|gpt|chatgpt|whisper|tts-|text-embedding-3|text-embedding-ada|text-moderation|davinci|babbage|o1|o3|o4', 100, 1, NULL, 1, 1795337126);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (5, 'claude', 'Claude', 'starts:claude,dot:anthropic', 100, 1, NULL, 1, 1795337127);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (6, 'google', 'Google', 'starts:imagen|veo|learnlm|lyria|text-embedding-0|text-multilingual-embedding,dot:google', 100, 1, NULL, 1, 1795337128);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (7, 'gemini', 'Gemini (Google)', 'starts:gemini|deep-research', 100, 1, NULL, 1, 1795337129);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (8, 'gemma', 'Gemma (Google)', 'starts:gemma|paligemma', 100, 1, NULL, 1, 1795337130);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (9, 'palm', 'PaLM (Google)', 'starts:palm-', 100, 1, NULL, 1, 1795337131);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (10, 'nanobanana', 'Nano Banana (Google)', 'starts:nano-banana|nanobanana', 100, 1, NULL, 1, 1795337132);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (11, 'meta', 'Meta', 'starts:meta-llama|llama,dot:meta', 100, 1, NULL, 1, 1795337133);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (12, 'metaai', 'MetaAI', 'starts:metaai', 100, 1, NULL, 1, 1795337134);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (13, 'mistral', 'Mistral', 'starts:mixtral|codestral|ministral|pixtral|voxtral|magistral|devstral|mathstral|open-mistral|open-mixtral|labs-mistral|labs-pixtral|mistral,dot:mistralai', 100, 1, NULL, 1, 1795337135);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (14, 'deepseek', 'DeepSeek', 'starts:deepseek|deepseek-ai', 100, 1, NULL, 1, 1795337136);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (15, 'chatglm', 'ChatGLM (智谱)', 'starts:zhipu|glm|chatglm|qingyan', 100, 1, NULL, 1, 1795337137);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (16, 'qwen', 'Qwen (千问)', 'starts:qwq|qvq|tongyi|wanx|wan2|wan,dot:qwen', 100, 1, NULL, 1, 1795337138);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (17, 'moonshot', 'Moonshot (月之暗面)', 'starts:moonshot|kimi|k3-,dot:moonshotai', 100, 1, NULL, 1, 1795337139);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (18, 'yi', 'Yi (零一万物)', 'starts:01-ai|01ai|yi-', 100, 1, NULL, 1, 1795337140);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (19, 'microsoft', 'Microsoft', 'starts:phi,dot:microsoft', 100, 1, NULL, 1, 1795337141);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (20, 'nvidia', 'Nvidia (Nemotron)', 'starts:hymba|nemotron|cosmos-|nv-embed,dot:nvidia', 100, 1, NULL, 1, 1795337142);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (21, 'grok', 'Grok (xAI)', 'starts:grok,dot:xai', 100, 1, NULL, 1, 1795337143);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (22, 'nova', 'Nova (AWS)', 'starts:nova-|titan-,dot:amazon', 100, 1, NULL, 1, 1795337144);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (23, 'commanda', 'CommandA (Cohere)', 'starts:command,dot:cohere', 100, 1, NULL, 1, 1795337145);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (24, 'aya', 'Aya (Cohere)', 'starts:c4ai-|tiny-aya|aya-', 100, 1, NULL, 1, 1795337146);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (25, 'ai21', 'Ai21Labs (Jamba)', 'starts:jamba,dot:ai21', 100, 1, NULL, 1, 1795337147);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (26, 'minimax', 'Minimax', 'starts:abab|hailuo,dot:minimax', 100, 1, NULL, 1, 1795337148);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (27, 'doubao', 'Doubao (豆包)', 'starts:bytedance|doubao|kat-coder|skylark|seedance-|seedream-|seed-', 100, 1, NULL, 1, 1795337149);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (28, 'agnesai', 'Agnes AI', 'starts:agnes', 100, 1, NULL, 1, 1795337150);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (29, 'yandex', 'Yandex', 'starts:yandex', 100, 1, NULL, 1, 1795337151);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (30, 'dalle', 'DALL·E (OpenAI)', 'starts:dall', 100, 1, NULL, 1, 1795337152);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (31, 'codex', 'Codex (OpenAI)', 'starts:codex', 100, 1, NULL, 1, 1795337153);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (32, 'sora', 'Sora (OpenAI)', 'starts:sora', 100, 1, NULL, 1, 1795337154);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (33, 'perplexity', 'Perplexity', 'starts:sonar|pplx|perplexity', 100, 1, NULL, 1, 1795337155);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (34, 'reka', 'Reka', 'starts:reka', 100, 1, NULL, 1, 1795337156);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (35, 'dbrx', 'DBRX (Databricks)', 'starts:dbrx|databricks', 100, 1, NULL, 1, 1795337157);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (36, 'snowflake', 'Snowflake', 'starts:arctic|snowflake', 100, 1, NULL, 1, 1795337158);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (37, 'ibm', 'IBM (Granite)', 'starts:granite', 100, 1, NULL, 1, 1795337159);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (38, 'lg', 'LG AI (KMMLU/EXAONE)', 'starts:exaone', 100, 1, NULL, 1, 1795337160);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (39, 'upstage', 'Upstage', 'starts:solar|upstage', 100, 1, NULL, 1, 1795337161);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (40, 'tii', 'Technology Innovation Institute (Falcon)', 'starts:falcon', 100, 1, NULL, 1, 1795337162);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (41, 'liquid', 'Liquid', 'starts:lfm|liquid', 100, 1, NULL, 1, 1795337163);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (42, 'inflection', 'Inflection', 'starts:inflection', 100, 1, NULL, 1, 1795337164);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (43, 'deepcogito', 'Deep Cogito', 'starts:deepcogito|cdg-', 100, 1, NULL, 1, 1795337165);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (44, 'arcee', 'Arcee', 'starts:arcee|trinity-', 100, 1, NULL, 1, 1795337166);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (45, 'essentialai', 'Essential AI', 'starts:essentialai', 100, 1, NULL, 1, 1795337167);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (46, 'briaai', 'BRIA AI', 'starts:bria|fibo', 100, 1, NULL, 1, 1795337168);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (47, 'stability', 'Stability (StableDiffusion)', 'starts:stable-|sdxl|sd3', 100, 1, NULL, 1, 1795337169);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (48, 'flux', 'Flux (black forest labs)', 'starts:flux', 100, 1, NULL, 1, 1795337170);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (49, 'ideogram', 'Ideogram', 'starts:ideogram', 100, 1, NULL, 1, 1795337171);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (50, 'recraft', 'Recraft', 'starts:recraft', 100, 1, NULL, 1, 1795337172);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (51, 'luma', 'Luma', 'starts:luma|photon', 100, 1, NULL, 1, 1795337173);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (52, 'runway', 'Runway', 'starts:runway', 100, 1, NULL, 1, 1795337174);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (53, 'pika', 'Pika', 'starts:pika', 100, 1, NULL, 1, 1795337175);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (54, 'midjourney', 'Midjourney', 'starts:midjourney', 100, 1, NULL, 1, 1795337176);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (55, 'elevenlabs', 'ElevenLabs', 'starts:elevenlabs', 100, 1, NULL, 1, 1795337177);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (56, 'fishaudio', 'FishAudio (Bert)', 'starts:fishaudio|fish-speech', 100, 1, NULL, 1, 1795337178);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (57, 'suno', 'Suno', 'starts:suno', 100, 1, NULL, 1, 1795337179);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (58, 'udio', 'Udio', 'starts:udio', 100, 1, NULL, 1, 1795337180);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (59, 'coqui', 'Coqui', 'starts:coqui', 100, 1, NULL, 1, 1795337181);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (60, 'jina', 'Jina AI', 'starts:jina', 100, 1, NULL, 1, 1795337182);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (61, 'voyage', 'Voyage', 'starts:voyage', 100, 1, NULL, 1, 1795337183);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (62, 'baai', 'BAAI (智源研究院)', 'starts:bge|aquila', 100, 1, NULL, 1, 1795337184);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (63, 'glmv', 'GLM-V', 'starts:glmv|cogvlm', 100, 1, NULL, 1, 1795337185);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (64, 'codegeex', 'CodeGeeX', 'starts:codegeex', 100, 1, NULL, 1, 1795337186);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (65, 'cogview', 'CogView', 'starts:cogview', 100, 1, NULL, 1, 1795337187);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (66, 'cogvideo', 'CogVideo', 'starts:cogvideo', 100, 1, NULL, 1, 1795337188);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (67, 'baichuan', 'Baichuan (百川)', 'starts:baichuan', 100, 1, NULL, 1, 1795337189);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (68, 'stepfun', 'Stepfun (阶跃星辰)', 'starts:step', 100, 1, NULL, 1, 1795337190);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (69, 'wenxin', 'Wenxin (文心)', 'starts:ernie|wenxin|baidu', 100, 1, NULL, 1, 1795337191);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (70, 'hunyuan', 'Hunyuan (腾讯混元)', 'starts:hunyuan|tencent|hy3|hy4|hy-', 100, 1, NULL, 1, 1795337192);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (71, 'spark', 'Spark (讯飞星火)', 'starts:spark', 100, 1, NULL, 1, 1795337193);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (72, 'sensenova', 'SenseNova (商汤)', 'starts:sensenova|sensechat|sensevoice|sensecoder', 100, 1, NULL, 1, 1795337194);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (73, 'internlm', 'InternLM', 'starts:internlm', 100, 1, NULL, 1, 1795337195);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (74, 'rwkv', 'RWKV', 'starts:rwkv', 100, 1, NULL, 1, 1795337196);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (75, 'xiaomimimo', 'Xiaomi MiMo', 'starts:mimo|xiaomi', 100, 1, NULL, 1, 1795337197);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (76, 'longcat', 'LongCat', 'starts:longcat', 100, 1, NULL, 1, 1795337198);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (77, 'skywork', 'Skywork (天工)', 'starts:skywork|tiangong', 100, 1, NULL, 1, 1795337199);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (78, 'kwaipilot', 'Kwaipilot', 'starts:kwaipilot', 100, 1, NULL, 1, 1795337200);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (79, 'kling', 'Kling (可灵)', 'starts:kling', 100, 1, NULL, 1, 1795337201);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (80, 'kolors', 'Kolors (快手可图)', 'starts:kolors', 100, 1, NULL, 1, 1795337202);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (81, 'vidu', 'Vidu', 'starts:vidu', 100, 1, NULL, 1, 1795337203);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (82, 'pixverse', 'PixVerse', 'starts:pixverse', 100, 1, NULL, 1, 1795337204);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (83, 'alephalpha', 'AlephAlpha', 'starts:alephalpha', 100, 1, NULL, 1, 1795337205);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (84, 'assemblyai', 'AssemblyAI', 'starts:assemblyai|universal-', 100, 1, NULL, 1, 1795337206);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (85, 'deepl', 'DeepL', 'starts:deepl', 100, 1, NULL, 1, 1795337207);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (86, 'doc2x', 'Doc2X', 'starts:doc2x', 100, 1, NULL, 1, 1795337208);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (87, 'docsearch', 'DocSearch', 'starts:docsearch', 100, 1, NULL, 1, 1795337209);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (88, 'infinigence', 'Infinigence (无问芯穹)', 'starts:infinigence', 100, 1, NULL, 1, 1795337210);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (89, 'livekit', 'LiveKit', 'starts:livekit', 100, 1, NULL, 1, 1795337211);
INSERT INTO model_vendor_rules (id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at) VALUES (90, 'vectorizerai', 'Vectorizer.AI', 'starts:vectorizer', 100, 1, NULL, 1, 1795337212);
-- model_vendor_rules: 90 rows
-- table oauth_providers
CREATE TABLE "oauth_providers" (
    provider             TEXT PRIMARY KEY,
    client_id            TEXT NOT NULL DEFAULT '',
    client_secret_cipher BLOB,
    is_enabled           INTEGER NOT NULL DEFAULT 0,
    updated_at           INTEGER NOT NULL,
    kind                 TEXT NOT NULL DEFAULT 'builtin' CHECK (kind IN ('builtin', 'custom')),
    display_name         TEXT,
    config               TEXT
, icon_url TEXT);
-- table oauth_states
CREATE TABLE oauth_states (
    state_hash TEXT PRIMARY KEY,
    provider   TEXT NOT NULL,
    mode       TEXT NOT NULL CHECK (mode IN ('login','link')),
    user_id    TEXT,
    verifier   TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);
-- table payment_notify_attempts
CREATE TABLE payment_notify_attempts (
    id          INTEGER PRIMARY KEY,
    provider_id INTEGER NOT NULL,
    topup_no    TEXT,
    outcome     TEXT    NOT NULL CHECK (outcome IN (
        'accepted','duplicate','rejected_signature','rejected_amount',
        'rejected_state','rejected_unknown','rejected_ip','rejected_provider_disabled')),
    source_ip   TEXT,
    digest      TEXT    NOT NULL,
    excerpt     TEXT,
    created_at  INTEGER NOT NULL
);
-- table payment_providers
CREATE TABLE "payment_providers" (
    id                  INTEGER PRIMARY KEY,
    -- kind = PaymentDriver 注册表的 wire 名(写路径校验;CHECK 放开)
    kind                TEXT    NOT NULL,
    name                TEXT    NOT NULL,
    api_base_url        TEXT    NOT NULL,
    pid                 TEXT    NOT NULL,
    secret_cipher       BLOB    NOT NULL,
    private_key_cipher   BLOB,
    params              TEXT    NOT NULL DEFAULT '',
    currency            TEXT    NOT NULL,
    network             TEXT    NOT NULL DEFAULT '',
    token               TEXT    NOT NULL DEFAULT '',
    notify_allow_cidrs  TEXT    NOT NULL DEFAULT '',
    enabled             INTEGER NOT NULL DEFAULT 0,
    sort_order          INTEGER NOT NULL DEFAULT 0,
    -- YTTERBIUM_V1 D7(令⑦):软删时间戳(NULL = 在用;非空 = 已归档)
    archived_at         INTEGER,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);
-- table physical_models
CREATE TABLE "physical_models" (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id        INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    vendor_model_id   TEXT NOT NULL,
    config            TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(config)),
    is_active         INTEGER NOT NULL DEFAULT 1
, model_uid TEXT);
-- table platform_receivables
CREATE TABLE platform_receivables (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id        TEXT NOT NULL,
    amount_micros  INTEGER NOT NULL CHECK (amount_micros > 0),
    settled_micros INTEGER NOT NULL DEFAULT 0 CHECK (settled_micros >= 0 AND settled_micros <= amount_micros),
    status         TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'cleared', 'written_off')),
    ref_kind       TEXT NOT NULL DEFAULT 'call',
    ref_id         TEXT NOT NULL,
    created_at     INTEGER NOT NULL,
    settled_at     INTEGER
);
-- table price_sync_runs
CREATE TABLE price_sync_runs (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    source         TEXT NOT NULL,
    started_at     INTEGER NOT NULL,
    finished_at    INTEGER,
    duration_ms    INTEGER,
    fetched        INTEGER NOT NULL DEFAULT 0,
    updated        INTEGER NOT NULL DEFAULT 0,
    skipped_locked INTEGER NOT NULL DEFAULT 0,
    unmatched      INTEGER NOT NULL DEFAULT 0,
    partial_source INTEGER NOT NULL DEFAULT 0,
    partial_hit    INTEGER NOT NULL DEFAULT 0,
    error          TEXT
, detail_json TEXT);
-- table price_versions
CREATE TABLE price_versions (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    scope        TEXT NOT NULL CHECK (scope IN ('platform_model','upstream_offer')),
    scope_id     INTEGER NOT NULL,
    version      INTEGER NOT NULL,
    price_json   TEXT NOT NULL,
    effective_at INTEGER NOT NULL,
    created_by   TEXT REFERENCES users(id) ON DELETE SET NULL,
    reason       TEXT NOT NULL DEFAULT '',
    created_at   INTEGER NOT NULL,
    UNIQUE(scope, scope_id, version)
);
-- table provider_credentials
CREATE TABLE "provider_credentials" (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id           INTEGER NOT NULL REFERENCES provider_instances(id) ON DELETE CASCADE,
    channel_credential_id INTEGER NOT NULL UNIQUE REFERENCES channel_credentials(id) ON DELETE CASCADE,
    submitter_user_id     TEXT REFERENCES users(id) ON DELETE SET NULL,
    auth_method           TEXT NOT NULL CHECK (auth_method IN ('api_key','token','account_password','cookie','oauth')),
    validated_at          INTEGER,
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL,
    credential_uid        TEXT,
    visibility            TEXT NOT NULL DEFAULT 'public'
                          CHECK (visibility IN ('private','public'))
);
-- table provider_credential_health
-- 四态唯一事实:active(服役)/ cooling(冷却,TTL)/ open(熔断,TTL)/ retired(退役)。
-- cooldown_count 支撑冷却升级;open_count 支撑熔断升级到退役。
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
CREATE INDEX idx_provider_credential_health_state
    ON provider_credential_health(state, cooldown_until);
-- table virtual_model_route_health
-- 健康对平台模型的关联路由负责(上游模型对平台模型负责);同一上游模型被多个
-- 平台模型引用时,只影响实际命中的那条关联。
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
-- table provider_instances
CREATE TABLE "provider_instances" (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    slug          TEXT NOT NULL UNIQUE,
    display_name  TEXT NOT NULL,
    driver_name   TEXT NOT NULL,
    channel_id    INTEGER NOT NULL UNIQUE REFERENCES channels(id) ON DELETE CASCADE,
    config        TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(config)),
    is_public INTEGER NOT NULL DEFAULT 1 CHECK (is_public IN (0,1)),
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
, instance_uid TEXT, tls_verify INTEGER NOT NULL DEFAULT 1 CHECK (tls_verify IN (0, 1)));
-- table reserved_groups
CREATE TABLE "reserved_groups" (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    is_builtin INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER))
);
INSERT INTO reserved_groups (id, name, is_builtin, created_at) VALUES (1, 'RFC 2142 邮箱角色', 1, 1795337123);
INSERT INTO reserved_groups (id, name, is_builtin, created_at) VALUES (2, '系统与官方角色', 1, 1795337123);
INSERT INTO reserved_groups (id, name, is_builtin, created_at) VALUES (3, '公共占位与测试', 1, 1795337123);
INSERT INTO reserved_groups (id, name, is_builtin, created_at) VALUES (4, '科技与云品牌', 1, 1795337123);
INSERT INTO reserved_groups (id, name, is_builtin, created_at) VALUES (5, '游戏与娱乐平台', 1, 1795337123);
INSERT INTO reserved_groups (id, name, is_builtin, created_at) VALUES (6, '产品与厂商(业务注册)', 1, 1795337123);
-- reserved_groups: 6 rows
-- table reserved_names
CREATE TABLE "reserved_names" (
    name       TEXT PRIMARY KEY,
    group_id   INTEGER NOT NULL REFERENCES reserved_groups(id) ON DELETE CASCADE,
    source     TEXT NOT NULL DEFAULT 'custom' CHECK (source IN ('builtin','custom')),
    reason     TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER))
);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('postmaster', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('hostmaster', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('webmaster', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('abuse', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('security', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('noc', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('usenet', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('news', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('uucp', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('ftp', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('mailer-daemon', 1, 'builtin', 'RFC 2142', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('admin', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('administrator', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('root', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('superuser', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('support', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('help', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('billing', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('payments', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('team', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('staff', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('official', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('system', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('api', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('www', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('mail', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('smtp', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('imap', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('pop', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('noreply', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('no-reply', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('donotreply', 2, 'builtin', '系统角色', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('hermes-router', 4, 'builtin', '品牌', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('test', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('testing', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('tester', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('demo', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('temp', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('tmp', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('example', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('sample', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('fake', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('placeholder', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('foo', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('bar', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('baz', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('qux', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('guest', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('anonymous', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('user', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('username', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('null', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('undefined', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('none', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('void', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('draft', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('backup', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('archive', 3, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('apple', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('icloud', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('cloud', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('cloudflare', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('google', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('microsoft', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('azure', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('aws', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('amazon', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('github', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('gitlab', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('bitbucket', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('docker', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('kubernetes', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('nvidia', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('huggingface', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('vercel', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('netlify', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('linux', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('windows', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('android', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('ios', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('python', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('javascript', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('rust', 4, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('epic', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('steam', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('valve', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('riot', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('mojang', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('minecraft', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('roblox', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('ubisoft', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('ea', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('blizzard', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('battlenet', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('rockstar', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('nintendo', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('playstation', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('xbox', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('twitch', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('youtube', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('discord', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('telegram', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('reddit', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('twitter', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('netflix', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('spotify', 5, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('token', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('tokenrs', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('model', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('models', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('openai', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('anthropic', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('claude', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('gemini', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('deepseek', 6, 'builtin', '', 1795337123);
INSERT INTO reserved_names (name, group_id, source, reason, created_at) VALUES ('openrouter', 6, 'builtin', '', 1795337123);
-- reserved_names: 116 rows
-- table routing_decisions
CREATE TABLE routing_decisions (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id       TEXT NOT NULL,
    virtual_model_id INTEGER NULL,
    layer            TEXT NULL,
    route_id         INTEGER NULL,
    channel_id       INTEGER NULL,
    endpoint_id      INTEGER NULL,
    credential_id    INTEGER NULL,
    action           TEXT NULL,
    failure_class    TEXT NULL,
    rule_id          INTEGER NULL,
    detail           TEXT NULL,
    elapsed_ms       INTEGER NULL,
    created_at       INTEGER NOT NULL
);
-- table routing_policies
CREATE TABLE "routing_policies" (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE,
    kind        TEXT NOT NULL,
    params_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(params_json)),
    is_active   INTEGER NOT NULL DEFAULT 1,
    created_at  INTEGER NOT NULL
);
-- table settlement_outbox
-- CALL_LEDGER_DECOUPLE_V1:调用结算的持久出站意图。请求事务只写意图,
-- 经济 worker 在独立事务中记账;event_id = request_id 提供恰好一次锚点。
CREATE TABLE settlement_outbox (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id        TEXT NOT NULL UNIQUE,
    event_type      TEXT NOT NULL,
    payload         TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','processing','done','dead')),
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL,
    last_error      TEXT,
    subject_user_id TEXT NOT NULL DEFAULT '',
    amount_micros   INTEGER NOT NULL DEFAULT 0 CHECK (amount_micros >= 0),
    projected_at    INTEGER,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);
-- table archive_state
-- COLD_ARCHIVE_V1:每张按量归档表的热水位;预聚合表永不随归档删除。
CREATE TABLE archive_state (
    table_name           TEXT PRIMARY KEY,
    watermark_id         INTEGER NOT NULL DEFAULT 0,
    watermark_created_at INTEGER NOT NULL DEFAULT 0,
    archived_rows        INTEGER NOT NULL DEFAULT 0,
    updated_at           INTEGER NOT NULL
);
-- table archive_runs
-- COLD_ARCHIVE_V1:冷归档文件清单(导出 → 校验 → 删除 → 完成)。
CREATE TABLE archive_runs (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    table_name  TEXT NOT NULL,
    file_path   TEXT NOT NULL,
    min_id      INTEGER NOT NULL,
    max_id      INTEGER NOT NULL,
    rows        INTEGER NOT NULL,
    bytes       INTEGER NOT NULL DEFAULT 0,
    status      TEXT NOT NULL DEFAULT 'exported'
                CHECK (status IN ('exported','verified','done','failed')),
    created_at  INTEGER NOT NULL,
    finished_at INTEGER,
    -- T7(2026-12-15 令⑦):管理面文件元数据(迁移 32→33 同列尾序)
    checksum        TEXT,
    companion_path  TEXT
);
-- table schema_migrations
-- MIGRATION_LEDGER_V1(2026-12-14 业主令⑫):迁移账本(代码派生行;
-- baseline 指纹 + 逐级升级 SQL 校验和;启动守卫在场即校验,缺失 = 待收编)。
CREATE TABLE schema_migrations (
    version    INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    checksum   TEXT NOT NULL,
    applied_at INTEGER NOT NULL
);
-- table system_settings
CREATE TABLE "system_settings" (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
INSERT INTO system_settings (key, value, updated_at) VALUES ('max_api_keys_per_user', '10', 1795337121);
INSERT INTO system_settings (key, value, updated_at) VALUES ('registration_enabled', 'true', 1795337121);
INSERT INTO system_settings (key, value, updated_at) VALUES ('login_password_enabled', 'true', 1795337121);
INSERT INTO system_settings (key, value, updated_at) VALUES ('email_otp_login_enabled', 'false', 1795337121);
INSERT INTO system_settings (key, value, updated_at) VALUES ('email_enabled', 'true', 1795337121);
INSERT INTO system_settings (key, value, updated_at) VALUES ('email_verification_enabled', 'false', 1795337121);
INSERT INTO system_settings (key, value, updated_at) VALUES ('api_key_prefix', 'sk', 1795337121);
INSERT INTO system_settings (key, value, updated_at) VALUES ('protocol_conversion_enabled', 'true', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('body_limit_mb_gateway', '64', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('body_limit_mb_api', '8', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('upstream_request_timeout_secs', '600', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('upstream_list_timeout_secs', '30', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('upstream_connect_timeout_secs', '10', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('stream_idle_timeout_secs', '120', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('batch_limit', '500', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('page_size_max', '100', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('group_summary_limit', '200', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('by_model_limit', '50', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('usage_max_range_days', '366', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_auth_rate_limit', 'Rate limited on authentication attempts for this IP; retry after {seconds} seconds.', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_model_not_found', 'The model `{model}` does not exist or you do not have access to it.', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_model_no_route', 'The requested model has no physical models routed; contact the administrator.', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_model_inactive', 'No routable upstream: every routed physical model or its channel is inactive; an administrator must re-enable at least one candidate.', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_protocol_unsupported', 'no native route for protocol ''{protocol}''; this model is served only via its routed upstream protocols (protocol conversion is disabled)', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_api_key_disabled', 'API key is disabled.', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_model_withdrawn', 'The model `{model}` exists but its offering is disabled by the administrator; pick another model or retry later.', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('leg_cooldown_secs', '60', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('expose_upstream_model', 'false', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_order_ttl_secs', '900', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_max_pending_orders', '1', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_create_rpm', '10', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_notify_rpm', '120', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_daily_limit_usd', '0', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_topup_min_usd', '5', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_topup_max_usd', '1000', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_request_timeout_secs', '10', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_cny_per_usd_micros', '0', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('usage_analytics_public', 'true', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('analytics_rate_limit_rpm', '30', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_analytics_rate_limit', 'Rankings rate limit exceeded for this user; retry after {seconds} seconds.', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('model_vendor_backfill', '0', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('upstream_attempt_cap', '6', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('login_throttle_base_delay_secs', '15', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('landing_enabled', 'true', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('rankings_public', 'true', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('ecosystem_public', 'true', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('models_public', 'true', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('site_avatar_url', '', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('resilience_backoff_multiplier_permille', '2000', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('resilience_backoff_cap_secs', '3600', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('resilience_failure_threshold', '1', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('resilience_half_open_probes', '1', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('resilience_max_cooldowns', '5', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('retry_same_leg_max', '0', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('retry_total_time_budget_ms', '0', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('attribution_rules_enabled', '1', 1795337122);
-- UNQUADPENTIUM_V1 令⑤(业主裁决):估算用量计费开关(缺省开)。
INSERT INTO system_settings (key, value, updated_at) VALUES ('billing_bill_estimated_usage', '1', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('decision_sample_rate', '1000', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('payment_checkout_guard_bypassed', 'false', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('error_insufficient_balance', 'Insufficient wallet balance to cover this request; top up your balance and retry.', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('analytics_hour_max_window_secs', '172800', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('ingress_lines_max', '10', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('price_auto_sync_enabled', 'false', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('price_sync_interval_hours', '6', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('catalog_auto_sync_enabled', 'false', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('catalog_sync_interval_hours', '24', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('resilience_error_rate_window_secs', '60', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('resilience_error_rate_min_samples', '20', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('resilience_error_rate_threshold_permille', '650', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('uptime_window_days', '30', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('redeem_code_url', '', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('redeem_code_note', '', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('community_groups', '[]', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('rematch_max_attempts', '8', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('rematch_on_empty', 'true', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('capacity_queue_wait_ms', '30000', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('capacity_queue_max_waiters', '1024', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('capacity_busy_ttl_secs', '30', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('catalog_window_hours', '3', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('topup_enabled', 'false', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('withdraw_enabled', 'false', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('brand_name', 'Hermes Router', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('jwt_access_ttl_secs', '900', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('jwt_refresh_ttl_secs', '604800', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('username_min_length', '4', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('username_max_length', '7', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('username_charset', 'alnum', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('password_min_length', '8', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('password_max_length', '128', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('password_require_upper', 'true', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('password_require_lower', 'true', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('password_require_digit', 'true', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('password_require_symbol', 'false', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('verification_code_length', '6', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('verification_code_ttl_secs', '600', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('verification_resend_interval_secs', '60', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('verification_daily_limit', '10', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('verification_max_attempts', '5', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('email_domain_policy', 'off', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('email_domain_whitelist', '', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('email_domain_blacklist', '', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('email_block_disposable', 'true', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('email_reject_aliases', 'false', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('oauth_signup_enabled', 'true', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('oauth_state_ttl_secs', '600', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('auth_rate_limit_rpm', '30', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('trusted_proxy_cidrs', '', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('oauth_unbind_enabled', 'false', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('brand_color', '', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('login_throttle_max_fails', '5', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('login_throttle_max_delay_secs', '600', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('invite_enabled', 'false', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('invite_required', 'false', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('wallet_hold_enabled', 'true', 1795337123);
INSERT INTO system_settings (key, value, updated_at) VALUES ('wallet_hold_ttl_secs', '900', 1795337123);
-- system_settings: 111 rows
-- table upstream_account_blocks
CREATE TABLE upstream_account_blocks (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id    INTEGER NOT NULL,
    account_key   TEXT    NOT NULL,
    credential_id INTEGER,
    reason_code   TEXT    NOT NULL,
    blocked_until INTEGER,
    created_at    INTEGER NOT NULL,
    resolved_by   TEXT,
    resolved_at   INTEGER
);
-- table upstream_oauth_flows
CREATE TABLE "upstream_oauth_flows" (
    id          TEXT PRIMARY KEY,
    channel_id  INTEGER NOT NULL,
    provider_id TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('authorization_code','device_code','qr','sms','direct_token')),
    state_hash  TEXT,
    payload     BLOB NOT NULL,
    expires_at  INTEGER NOT NULL
);
-- table usage_rollup_hourly
-- UNPENTPENTIUM_V1(WO-153 令①):record_type 入表入主键 —— 预聚合承载**全部三型**
-- (consumption/production/own)。此前只收消费行 ⇒ 「调用侧全量(consumption ∪ own)」
-- 与生产向聚合只能回落明细轨逐行扫描(请求内实时计算 = CPU 可被放大)。
-- 读面一律以 record_type 谓词分向(唯一住址 = UsageSpec::where_rollup)。
CREATE TABLE "usage_rollup_hourly" (
    hour_ts           INTEGER NOT NULL,
    user_id           TEXT    NOT NULL DEFAULT '',
    api_key_id        INTEGER NOT NULL DEFAULT 0,
    virtual_model_id  INTEGER NOT NULL DEFAULT 0,
    channel_id        INTEGER NOT NULL DEFAULT 0,
    physical_model_id INTEGER NOT NULL DEFAULT 0,
    credential_id     INTEGER NOT NULL DEFAULT 0,
    status            INTEGER NOT NULL,
    record_type       TEXT    NOT NULL DEFAULT 'consumption',
    calls             INTEGER NOT NULL DEFAULT 0,
    prompt_tokens     INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens      INTEGER NOT NULL DEFAULT 0,
    cached_tokens     INTEGER NOT NULL DEFAULT 0,
    cost_micros       INTEGER NOT NULL DEFAULT 0,   -- 定价应扣 Σquote
    client_error_calls INTEGER NOT NULL DEFAULT 0,
    protection_rejected_calls INTEGER NOT NULL DEFAULT 0,
    payable_micros    INTEGER NOT NULL DEFAULT 0, billing_error_calls INTEGER NOT NULL DEFAULT 0, latency_ms_total INTEGER NOT NULL DEFAULT 0,   -- 原价 Σlist
    -- WO-149 T4(业主令③):流量小时聚合(Σ;口径同 call_logs 三列)
    upstream_bytes    INTEGER NOT NULL DEFAULT 0,
    downstream_bytes  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (hour_ts, user_id, api_key_id, virtual_model_id,
                 channel_id, physical_model_id, credential_id, status, record_type)
) WITHOUT ROWID;
-- table usage_rollup_dim_hourly
-- UNPENTPENTIUM_V1(WO-153 令①):**识别维**预聚合(客户端 / 模型厂商 / 错误来源)。
-- 这三维在 call_logs 上是原串事实(UA / 厂商快照),主 rollup 主键装不下;
-- 归一到**识别条目键**(client_registry / vendor_registry)后落本表 ⇒ 基数有界
-- (未命中统一 'other'),读面零归一、零 SELECT DISTINCT、零 TEMP 表。
-- 维护点 = 落账写入路径(与 call_logs 插入同事务;归一需要 Rust 规则表,SQL 触发器
-- 无法分类,故本表不由触发器维护),重建 = rebuild_rollup 同源。
CREATE TABLE "usage_rollup_dim_hourly" (
    dim               TEXT    NOT NULL,   -- client | model_vendor | error_source
    dim_key           TEXT    NOT NULL,   -- 归一后条目键;'other' = 未命中
    hour_ts           INTEGER NOT NULL,
    record_type       TEXT    NOT NULL DEFAULT 'consumption',
    status            INTEGER NOT NULL,
    calls             INTEGER NOT NULL DEFAULT 0,
    prompt_tokens     INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens      INTEGER NOT NULL DEFAULT 0,
    cached_tokens     INTEGER NOT NULL DEFAULT 0,
    cost_micros       INTEGER NOT NULL DEFAULT 0,
    payable_micros    INTEGER NOT NULL DEFAULT 0,
    client_error_calls INTEGER NOT NULL DEFAULT 0,
    protection_rejected_calls INTEGER NOT NULL DEFAULT 0,
    billing_error_calls INTEGER NOT NULL DEFAULT 0,
    latency_ms_total  INTEGER NOT NULL DEFAULT 0,
    upstream_bytes    INTEGER NOT NULL DEFAULT 0,
    downstream_bytes  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (dim, dim_key, record_type, hour_ts, status)
) WITHOUT ROWID;
-- table usage_rollup_dim_user_hourly
-- UNPENTPENTIUM_V1(WO-153 令①;业主裁决 2026-11-26 = 方案 A「精确」):识别维 × 用户
-- 预聚合。**为什么单独一张表**：`COUNT(DISTINCT user_id)` 不可由小时聚合相加
-- （同一人跨桶会重复计），公开榜 `metric=users` 与桶内人数只能落到 per-user 行；
-- 行数随**真实活跃用户**增长（不受恶意 UA 洪泛放大 —— 键已在写入期归一为闭集条目）。
CREATE TABLE "usage_rollup_dim_user_hourly" (
    dim           TEXT    NOT NULL,   -- client | model_vendor
    dim_key       TEXT    NOT NULL,   -- 归一后条目键;'other' = 未命中
    user_id       TEXT    NOT NULL DEFAULT '',
    hour_ts       INTEGER NOT NULL,
    record_type   TEXT    NOT NULL DEFAULT 'consumption',
    calls         INTEGER NOT NULL DEFAULT 0,
    total_tokens  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (dim, dim_key, user_id, record_type, hour_ts)
) WITHOUT ROWID;
-- table usage_call_rollup_hourly
-- UNPENTSEPTIUM_V1(WO-155 D3/T2 + D4/T3):**调用度量轨** —— 只由调用事实行
-- (record_type='consumption',归属 own/other)递增;主键不含任何类型/归属维度。
-- `credential_ownership` 作非键列服务方向筛选(同键内归属恒同:由凭证提交者决定)。
-- 账务腿(production)仍住 `usage_rollup_hourly`,两表同事务维护、同式重建。
CREATE TABLE "usage_call_rollup_hourly" (
    hour_ts           INTEGER NOT NULL,
    user_id           TEXT    NOT NULL DEFAULT '',
    api_key_id        INTEGER NOT NULL DEFAULT 0,
    virtual_model_id  INTEGER NOT NULL DEFAULT 0,
    channel_id        INTEGER NOT NULL DEFAULT 0,
    physical_model_id INTEGER NOT NULL DEFAULT 0,
    credential_id     INTEGER NOT NULL DEFAULT 0,
    status            INTEGER NOT NULL,
    credential_ownership TEXT NOT NULL DEFAULT 'other'
        CHECK (credential_ownership IN ('own', 'other')),
    calls             INTEGER NOT NULL DEFAULT 0,
    prompt_tokens     INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens      INTEGER NOT NULL DEFAULT 0,
    cached_tokens     INTEGER NOT NULL DEFAULT 0,
    cost_micros       INTEGER NOT NULL DEFAULT 0,
    client_error_calls INTEGER NOT NULL DEFAULT 0,
    protection_rejected_calls INTEGER NOT NULL DEFAULT 0,
    payable_micros    INTEGER NOT NULL DEFAULT 0, billing_error_calls INTEGER NOT NULL DEFAULT 0, latency_ms_total INTEGER NOT NULL DEFAULT 0,
    upstream_bytes    INTEGER NOT NULL DEFAULT 0,
    downstream_bytes  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (hour_ts, user_id, api_key_id, virtual_model_id,
                 channel_id, physical_model_id, credential_id, status)
) WITHOUT ROWID;
-- table usage_call_rollup_dim_hourly
-- UNPENTSEPTIUM_V1(T2):识别维**调用轨**(口径/维护点与 `usage_call_rollup_hourly` 同)。
CREATE TABLE "usage_call_rollup_dim_hourly" (
    dim               TEXT    NOT NULL,
    dim_key           TEXT    NOT NULL,
    hour_ts           INTEGER NOT NULL,
    credential_ownership TEXT NOT NULL DEFAULT 'other'
        CHECK (credential_ownership IN ('own', 'other')),
    status            INTEGER NOT NULL,
    calls             INTEGER NOT NULL DEFAULT 0,
    prompt_tokens     INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens      INTEGER NOT NULL DEFAULT 0,
    cached_tokens     INTEGER NOT NULL DEFAULT 0,
    cost_micros       INTEGER NOT NULL DEFAULT 0,
    payable_micros    INTEGER NOT NULL DEFAULT 0,
    client_error_calls INTEGER NOT NULL DEFAULT 0,
    protection_rejected_calls INTEGER NOT NULL DEFAULT 0,
    billing_error_calls INTEGER NOT NULL DEFAULT 0,
    latency_ms_total  INTEGER NOT NULL DEFAULT 0,
    upstream_bytes    INTEGER NOT NULL DEFAULT 0,
    downstream_bytes  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (dim, dim_key, hour_ts, status)
) WITHOUT ROWID;
-- table usage_call_rollup_dim_user_hourly
-- UNPENTSEPTIUM_V1(T2):识别维 × 用户**调用轨**(per-user 行保 `COUNT(DISTINCT user_id)`)。
CREATE TABLE "usage_call_rollup_dim_user_hourly" (
    dim           TEXT    NOT NULL,
    dim_key       TEXT    NOT NULL,
    user_id       TEXT    NOT NULL DEFAULT '',
    hour_ts       INTEGER NOT NULL,
    credential_ownership TEXT NOT NULL DEFAULT 'other'
        CHECK (credential_ownership IN ('own', 'other')),
    calls         INTEGER NOT NULL DEFAULT 0,
    total_tokens  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (dim, dim_key, user_id, hour_ts)
) WITHOUT ROWID;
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
-- table user_oauth_identities
CREATE TABLE "user_oauth_identities" (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id             TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider            TEXT NOT NULL,
    provider_account_id TEXT NOT NULL,
    provider_username   TEXT NOT NULL DEFAULT '',
    created_at          INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)), provider_email TEXT NULL, provider_created_at INTEGER NULL, profile_json TEXT NULL, synced_at INTEGER NULL,
    UNIQUE (provider, provider_account_id)
);
-- table users
CREATE TABLE "users" (
    id               TEXT PRIMARY KEY,
    username         TEXT NOT NULL UNIQUE,
    email            TEXT UNIQUE COLLATE NOCASE,
    password_hash    TEXT NOT NULL,
    is_admin         INTEGER NOT NULL DEFAULT 0,
    is_active        INTEGER NOT NULL DEFAULT 1,
    email_verified   INTEGER NOT NULL DEFAULT 1,
    token_version    INTEGER NOT NULL DEFAULT 0,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL,
    is_initial_admin INTEGER NOT NULL DEFAULT 0,
    last_login_ip    TEXT NOT NULL DEFAULT '',
    last_login_at    INTEGER,
    is_tester        INTEGER NOT NULL DEFAULT 0,
    admin_role       TEXT NOT NULL DEFAULT 'none'
);
-- table virtual_model_routes
CREATE TABLE virtual_model_routes (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    virtual_model_id INTEGER NOT NULL REFERENCES virtual_models(id) ON DELETE CASCADE,
    physical_model_id INTEGER NOT NULL REFERENCES physical_models(id) ON DELETE CASCADE,
    weight           INTEGER NOT NULL DEFAULT 100,
    priority         INTEGER NOT NULL DEFAULT 0,
    is_active        INTEGER NOT NULL DEFAULT 1,
    UNIQUE(virtual_model_id, physical_model_id)
);
-- table virtual_models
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
-- table model_tags
-- 公共模型标签库:平台模型只存标签名(JSON 快照),候选集唯一来源 = 本表。
CREATE TABLE model_tags (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    color       TEXT,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)),
    created_at  INTEGER NOT NULL
);
-- table wallet_holds
CREATE TABLE wallet_holds (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- 幂等锚 = 请求号(同请求重放零二次冻结)
    request_id      TEXT NOT NULL UNIQUE,
    hold_micros     INTEGER NOT NULL CHECK (hold_micros > 0),
    -- 三态:held(在途)/ settled(结算消费)/ expired(超期回收)
    state           TEXT NOT NULL DEFAULT 'held'
                    CHECK (state IN ('held', 'settled', 'expired')),
    settled_micros  INTEGER NOT NULL DEFAULT 0 CHECK (settled_micros >= 0),
    refund_micros   INTEGER NOT NULL DEFAULT 0 CHECK (refund_micros >= 0),
    -- 实扣超出估算的欠额(> 0 即观测面红态;资金事实仍由应收切片承载)
    unbilled_micros INTEGER NOT NULL DEFAULT 0 CHECK (unbilled_micros >= 0),
    created_at      INTEGER NOT NULL,
    expires_at      INTEGER NOT NULL
);
-- table wallet_topups
CREATE TABLE "wallet_topups" (
    id                    INTEGER PRIMARY KEY,
    topup_no              TEXT    NOT NULL UNIQUE,
    user_id               TEXT    NOT NULL,
    provider_id           INTEGER NOT NULL REFERENCES "payment_providers"(id) ON DELETE RESTRICT,
    purpose               TEXT    NOT NULL CHECK (purpose IN ('topup','plan')),
    plan_id               INTEGER,
    cycle_code            TEXT,
    amount_micros         INTEGER NOT NULL CHECK (amount_micros > 0),
    -- 通道侧币种与其上的冻结应收额(该币种 micro 单位;入账轴永不看它)
    currency              TEXT    NOT NULL DEFAULT 'usd' CHECK (currency IN ('usd','cny')),
    provider_amount_micros INTEGER NOT NULL CHECK (provider_amount_micros > 0),
    fx_rate_micros        INTEGER NOT NULL DEFAULT 0 CHECK (fx_rate_micros >= 0),
    status                TEXT    NOT NULL DEFAULT 'pending'
                          CHECK (status IN ('pending','paid','settled','expired','canceled','failed')),
    provider_trade_no     TEXT,
    credited_tx_id        INTEGER,
    subscription_id       INTEGER,
    price_drift_micros    INTEGER,
    failure_code          TEXT,
    expires_at            INTEGER NOT NULL,
    paid_at               INTEGER,
    settled_at            INTEGER,
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL, checkout_kind TEXT NOT NULL DEFAULT '', checkout_payload TEXT NOT NULL DEFAULT '', canceled_at INTEGER, canceled_by TEXT,
    CHECK ((purpose = 'plan') = (plan_id IS NOT NULL)),
    CHECK ((purpose = 'plan') = (cycle_code IS NOT NULL)),
    -- 两轨互斥完备:USD 单 = 无率且通道侧额即入账额;CNY 单 = 必有正率
    CHECK (
        (currency = 'usd' AND fx_rate_micros = 0 AND provider_amount_micros = amount_micros)
        OR (currency = 'cny' AND fx_rate_micros > 0)
    )
);
-- table wallet_transactions
CREATE TABLE "wallet_transactions" (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind          TEXT NOT NULL CHECK (kind IN ('topup','adjust','usage','producer_income','withdraw','redeem')),
    amount_micros INTEGER NOT NULL,
    balance_after INTEGER NOT NULL,
    ref_id        TEXT,
    memo          TEXT NOT NULL DEFAULT '',
    created_at    INTEGER NOT NULL
, counterparty_kind TEXT NOT NULL DEFAULT 'platform'
    CHECK (counterparty_kind IN ('platform', 'external', 'user')), counterparty_id TEXT);
-- table wallets
CREATE TABLE "wallets" (
    user_id        TEXT PRIMARY KEY REFERENCES "users"(id) ON DELETE CASCADE,
    balance_micros INTEGER NOT NULL DEFAULT 0 CHECK (balance_micros >= 0),
    updated_at     INTEGER NOT NULL
);
-- table withdrawal_orders
CREATE TABLE withdrawal_orders (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    withdrawal_no  TEXT NOT NULL UNIQUE,
    user_id        TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    amount_micros  INTEGER NOT NULL CHECK (amount_micros > 0),
    currency       TEXT NOT NULL DEFAULT 'usd' CHECK (currency IN ('usd','cny')),
    status         TEXT NOT NULL CHECK (status IN ('requested','paid','rejected')),
    -- 打款凭证(人工填;打款腿账本引用锚)
    psp_ref        TEXT,
    -- 驳回原因(必填语义由 API 判)
    failure_reason TEXT,
    requested_at   INTEGER NOT NULL,
    decided_by     TEXT REFERENCES users(id) ON DELETE SET NULL,
    decided_at     INTEGER,
    updated_at     INTEGER NOT NULL
);
-- table gifts
-- PROMOTION_V1(2026-12-13 业主令①②③):礼品 = 可发放物,kind 与载荷解耦;
-- balance/tokens/subscription 三形态,领取方经 gift_issues 统一发放。
CREATE TABLE gifts (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    code          TEXT NOT NULL COLLATE NOCASE,
    kind          TEXT NOT NULL CHECK (kind IN ('balance', 'tokens', 'subscription')),
    title         TEXT NOT NULL DEFAULT '',
    description   TEXT NOT NULL DEFAULT '',
    amount_micros INTEGER CHECK (amount_micros IS NULL OR amount_micros > 0),
    tokens        INTEGER CHECK (tokens IS NULL OR tokens > 0),
    plan_code     TEXT,
    valid_days    INTEGER NOT NULL DEFAULT 30 CHECK (valid_days >= 0),
    is_enabled    INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    CHECK (
        (kind = 'balance' AND amount_micros IS NOT NULL AND tokens IS NULL AND plan_code IS NULL)
        OR (kind = 'tokens' AND tokens IS NOT NULL AND amount_micros IS NULL AND plan_code IS NULL)
        OR (kind = 'subscription' AND plan_code IS NOT NULL AND amount_micros IS NULL AND tokens IS NULL)
    )
);
-- table gift_models
CREATE TABLE gift_models (
    gift_id          INTEGER NOT NULL REFERENCES gifts(id) ON DELETE CASCADE,
    virtual_model_id INTEGER NOT NULL,
    PRIMARY KEY (gift_id, virtual_model_id)
);
-- table tasks
-- 原 reward_gates 归位:任务 = 可验证条件(kind + params),由活动引用。
CREATE TABLE tasks (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code        TEXT NOT NULL COLLATE NOCASE,
    task_kind   TEXT NOT NULL,
    params      TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(params)),
    title       TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    is_enabled  INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    deleted_at  INTEGER,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
-- table activities
-- 活动 = 多任务 + 一个礼品 + 时间窗 + 频次/弹窗。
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
-- table activity_tasks
CREATE TABLE activity_tasks (
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE CASCADE,
    task_id     INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    PRIMARY KEY (activity_id, task_id)
);
-- table activity_gifts
CREATE TABLE activity_gifts (
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE CASCADE,
    gift_id     INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    PRIMARY KEY (activity_id, gift_id)
);
-- table activity_claims
CREATE TABLE activity_claims (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    claim_uid   TEXT NOT NULL UNIQUE,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE RESTRICT,
    evidence    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(evidence)),
    claimed_at  INTEGER NOT NULL
);
-- table gift_code_batches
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
-- table gift_codes
CREATE TABLE gift_codes (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id    INTEGER NOT NULL REFERENCES gift_code_batches(id) ON DELETE CASCADE,
    code_hash   TEXT NOT NULL UNIQUE,
    code_cipher BLOB,
    code_hint   TEXT NOT NULL DEFAULT '',
    max_uses    INTEGER NOT NULL DEFAULT 1 CHECK (max_uses >= 1),
    expires_at  INTEGER,
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at  INTEGER NOT NULL
);
-- table gift_code_batch_gifts
CREATE TABLE gift_code_batch_gifts (
    batch_id INTEGER NOT NULL REFERENCES gift_code_batches(id) ON DELETE CASCADE,
    gift_id  INTEGER NOT NULL REFERENCES gifts(id) ON DELETE RESTRICT,
    PRIMARY KEY (batch_id, gift_id)
);
-- table gift_code_claims
CREATE TABLE gift_code_claims (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code_id     INTEGER NOT NULL REFERENCES gift_codes(id) ON DELETE CASCADE,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    redeemed_at INTEGER NOT NULL,
    UNIQUE (code_id, user_id)
);
-- table gift_issues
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
-- table quota_cards
CREATE TABLE quota_cards (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    card_uid      TEXT NOT NULL UNIQUE,
    user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    gift_id       INTEGER REFERENCES gifts(id) ON DELETE SET NULL,
    claim_id      INTEGER REFERENCES activity_claims(id) ON DELETE SET NULL,
    title         TEXT NOT NULL DEFAULT '',
    tokens_total  INTEGER NOT NULL CHECK (tokens_total > 0),
    tokens_used   INTEGER NOT NULL DEFAULT 0 CHECK (tokens_used >= 0 AND tokens_used <= tokens_total),
    valid_from    INTEGER NOT NULL,
    expires_at    INTEGER,
    revoked_at    INTEGER,
    created_at    INTEGER NOT NULL,
    CHECK (expires_at IS NULL OR expires_at >= valid_from)
);
-- table quota_card_models
CREATE TABLE quota_card_models (
    card_id          INTEGER NOT NULL REFERENCES quota_cards(id) ON DELETE CASCADE,
    virtual_model_id INTEGER NOT NULL,
    name_snapshot    TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (card_id, virtual_model_id)
);
-- table quota_card_usage
CREATE TABLE quota_card_usage (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    card_id          INTEGER NOT NULL REFERENCES quota_cards(id) ON DELETE CASCADE,
    request_id       TEXT NOT NULL UNIQUE,
    virtual_model_id INTEGER NOT NULL DEFAULT 0,
    tokens           INTEGER NOT NULL CHECK (tokens >= 0),
    covered_micros   INTEGER NOT NULL DEFAULT 0 CHECK (covered_micros >= 0),
    created_at       INTEGER NOT NULL
);
-- table oauth_binding_tokens
-- UNHEXPENTIUM_V1(WO-162 令②):用户绑定平台的访问令牌(GitHub Star 校验用)。
-- 密文落库(可逆 AEAD;AAD=user+provider),仅受控 reveal 回显;解绑即删;轮换覆盖。
CREATE TABLE oauth_binding_tokens (
    user_id              TEXT NOT NULL,
    provider             TEXT NOT NULL,
    token_cipher         BLOB NOT NULL,
    refresh_token_cipher BLOB,
    expires_at           INTEGER,
    scope                TEXT NOT NULL DEFAULT '',
    provider_account_id  TEXT NOT NULL DEFAULT '',
    updated_at           INTEGER NOT NULL,
    PRIMARY KEY (user_id, provider)
);
-- table video_tasks
-- OpenAI Videos async task: gateway-issued id, upstream task id, billing snapshot.
-- The driver is stateless; persistence and polling ownership live here.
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
-- index idx_video_tasks_user
CREATE INDEX idx_video_tasks_user ON video_tasks(user_id, created_at DESC);
-- index idx_video_tasks_expiry
CREATE INDEX idx_video_tasks_expiry ON video_tasks(expires_at);
-- index idx_quota_card_models_model
CREATE INDEX idx_quota_card_models_model ON quota_card_models(virtual_model_id, card_id);
-- index idx_quota_card_usage_card
CREATE INDEX idx_quota_card_usage_card ON quota_card_usage(card_id, created_at);
-- index idx_quota_cards_user
CREATE INDEX idx_quota_cards_user ON quota_cards(user_id, expires_at, id);
-- index idx_debug_captures_created
CREATE INDEX idx_debug_captures_created ON debug_captures(created_at DESC);
-- index idx_gifts_live
CREATE INDEX idx_gifts_live ON gifts(is_enabled, deleted_at);
CREATE UNIQUE INDEX ux_gifts_code ON gifts(code) WHERE deleted_at IS NULL;
-- index idx_gift_models_model
CREATE INDEX idx_gift_models_model ON gift_models(virtual_model_id, gift_id);
-- index idx_tasks_live
CREATE INDEX idx_tasks_live ON tasks(is_enabled, deleted_at);
CREATE UNIQUE INDEX ux_tasks_code ON tasks(code) WHERE deleted_at IS NULL;
-- index idx_activities_live
CREATE INDEX idx_activities_live ON activities(is_enabled, deleted_at, popup);
CREATE UNIQUE INDEX ux_activities_code ON activities(code) WHERE deleted_at IS NULL;
-- index idx_activity_gifts_gift
CREATE INDEX idx_activity_gifts_gift ON activity_gifts(gift_id);
-- index idx_activity_tasks_task
CREATE INDEX idx_activity_tasks_task ON activity_tasks(task_id);
-- index idx_activity_claims_activity
CREATE INDEX idx_activity_claims_activity ON activity_claims(activity_id, claimed_at);
CREATE INDEX idx_activity_claims_user_activity ON activity_claims(user_id, activity_id, claimed_at);
CREATE INDEX idx_activity_claims_user ON activity_claims(user_id, claimed_at);
-- index idx_gift_code_batch_gifts_gift
CREATE INDEX idx_gift_code_batch_gifts_gift ON gift_code_batch_gifts(gift_id);
-- index idx_gift_codes_batch
CREATE INDEX idx_gift_codes_batch ON gift_codes(batch_id);
CREATE INDEX idx_gift_codes_status ON gift_codes(is_active, expires_at);
-- index idx_gift_code_claims_code
CREATE INDEX idx_gift_code_claims_code ON gift_code_claims(code_id);
CREATE INDEX idx_gift_code_claims_user ON gift_code_claims(user_id, redeemed_at);
-- index idx_gift_issues_status
CREATE INDEX idx_gift_issues_status ON gift_issues(status, created_at);
CREATE INDEX idx_gift_issues_user ON gift_issues(user_id, created_at);
-- index idx_user_sessions_user
CREATE INDEX idx_user_sessions_user ON user_sessions(user_id, revoked_at, expires_at);
CREATE INDEX idx_user_sessions_expiry ON user_sessions(expires_at);
-- index idx_oauth_identities_user
-- WO-162:奖励任务证据按用户查绑定平台(原表仅有 UNIQUE(provider,account_id))。
CREATE INDEX idx_oauth_identities_user ON user_oauth_identities(user_id, provider);
-- index idx_call_rollup_dim_user_key
-- WO-162:客户端识别任务按 (dim,user,key) 点查(原索引 (dim,hour) 无法命中用户维)。
CREATE INDEX idx_call_rollup_dim_user_key ON usage_call_rollup_dim_user_hourly(dim, user_id, dim_key);
-- UNHEXPENTIUM_V1(WO-162 令⑤):公共页脚四个展示配置(匿名面下发;管理台可改)。
INSERT INTO system_settings (key, value, updated_at) VALUES ('footer_enabled', 'true', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('footer_tagline', '', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('footer_links', '[]', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('footer_legal', '', 1795337122);
-- WO-164 令③:调试模式(原始报文留存;默认关闭)
INSERT INTO system_settings (key, value, updated_at) VALUES ('debug_capture_enabled', 'false', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('debug_capture_limit', '500', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('debug_capture_body_max_kb', '8192', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('debug_capture_total_mb', '512', 1795337122);
-- WO-164 令⑦:隐私政策/服务条款(默认停用;内容按语言 JSON 映射)
INSERT INTO system_settings (key, value, updated_at) VALUES ('legal_privacy_enabled', 'false', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('legal_terms_enabled', 'false', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('legal_privacy_content', '{}', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('legal_terms_content', '{}', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('archive_call_logs_rows', '1000000', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('archive_wallet_tx_rows', '1000000', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('archive_ledger_rows', '2000000', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('archive_outbox_rows', '100000', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('archive_quota_usage_rows', '500000', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('archive_low_water_pct', '50', 1795337122);
INSERT INTO system_settings (key, value, updated_at) VALUES ('archive_batch_rows', '100000', 1795337122);
-- index idx_admin_events_at
CREATE INDEX idx_admin_events_at ON admin_events(at);
-- index idx_announcement_reads_user
CREATE INDEX idx_announcement_reads_user ON announcement_reads(user_id);
-- index idx_announcements_feed
CREATE INDEX idx_announcements_feed ON announcements(status, published_at DESC);
-- index idx_api_keys_user
CREATE INDEX idx_api_keys_user ON api_keys(user_id);
-- index idx_auth_events_user
CREATE INDEX idx_auth_events_user ON auth_events(user_id, id DESC);
-- index idx_auth_events_created
CREATE INDEX idx_auth_events_created ON auth_events(created_at);
-- index idx_call_logs_settlement_ref
CREATE INDEX idx_call_logs_settlement_ref ON call_logs(settlement_ref) WHERE settlement_ref IS NOT NULL;
-- index idx_call_matches_created
CREATE INDEX idx_call_matches_created ON call_matches(created_at);
-- index idx_call_matches_request
CREATE INDEX idx_call_matches_request ON call_matches(request_id, attempt_no);
-- index idx_catalog_entries_family
CREATE INDEX idx_catalog_entries_family ON model_catalog_entries(family_key);
-- index idx_catalog_entries_source
CREATE INDEX idx_catalog_entries_source ON model_catalog_entries(source);
-- index idx_catalog_entries_vendor
CREATE INDEX idx_catalog_entries_vendor ON model_catalog_entries(vendor_key);
-- index idx_catalog_snapshots_time
CREATE INDEX idx_catalog_snapshots_time
    ON model_catalog_snapshots(source, created_at DESC);
-- index idx_channel_credentials_channel
CREATE INDEX idx_channel_credentials_channel
    ON channel_credentials(channel_id, is_active);
-- index idx_channel_credentials_oauth
CREATE INDEX idx_channel_credentials_oauth
    ON channel_credentials(channel_id, kind, expires_at);
-- index idx_channel_endpoints_channel
CREATE INDEX idx_channel_endpoints_channel
    ON channel_endpoints(channel_id, is_active, priority);
-- index idx_channels_slug
CREATE UNIQUE INDEX idx_channels_slug ON channels(slug);
-- index idx_cl_active
CREATE INDEX idx_cl_active ON call_logs(started_at, id) WHERE status IS NULL;
-- index idx_cl_apikey_ts
CREATE INDEX idx_cl_apikey_ts ON call_logs(api_key_id, started_at, id);
-- index idx_cl_channel_ts
CREATE INDEX idx_cl_channel_ts ON call_logs(channel_id, started_at, id);
-- index idx_cl_consumption_request
CREATE UNIQUE INDEX idx_cl_consumption_request ON call_logs(request_id) WHERE record_type = 'consumption';
-- index idx_cl_cred_ts
CREATE INDEX idx_cl_cred_ts ON call_logs(credential_id, started_at, id);
-- index idx_cl_model_vendor 退役(WO-150 T4:名称键列已删,厂商维走
-- pm_name_snapshot/JOIN 事实键)
-- index idx_cl_pm_ts
CREATE INDEX idx_cl_pm_ts ON call_logs(physical_model_id, started_at, id);
-- index idx_cl_started
CREATE INDEX idx_cl_started ON call_logs(started_at, id);
-- UNQUADTRIHEXIUM_V1 T3(WO-148):小时级对账/巡检按 created_at 窗口过滤的索引支撑
-- (事故根因之一:窗口谓词无索引 → 对账全表扫描 >1h 独占单连接池)。
CREATE INDEX idx_call_logs_created_at ON call_logs(created_at);
-- UNQUADTRIHEXIUM_V1 T3(WO-148):对账 Q1 的 NOT EXISTS 关联探针索引
-- (事故根因:无索引 → 每钱包行探针全表扫 call_logs,单块 407s)。
CREATE INDEX idx_call_logs_settlement_ref_user ON call_logs(settlement_ref, user_id);
-- index idx_cl_status_ts
CREATE INDEX idx_cl_status_ts ON call_logs(status, started_at, id);
-- index idx_cl_ts
CREATE INDEX idx_cl_ts ON call_logs(created_at);
-- index idx_cl_type_ts
CREATE INDEX idx_cl_type_ts ON call_logs(record_type, started_at, id);
-- index idx_cl_user_ts
CREATE INDEX idx_cl_user_ts ON call_logs(user_id, started_at, id);
-- index idx_cl_user_type_ts
CREATE INDEX idx_cl_user_type_ts ON call_logs(user_id, record_type, started_at, id);
-- index idx_cl_vm_ts
CREATE INDEX idx_cl_vm_ts ON call_logs(virtual_model_id, started_at, id);
-- index idx_client_whitelist_active
CREATE INDEX idx_client_whitelist_active ON client_whitelist(is_active, priority, id);
-- index idx_email_domain_rules_active
CREATE INDEX idx_email_domain_rules_active ON email_domain_rules(is_active, priority, id);
-- index idx_error_rules_priority
CREATE INDEX idx_error_rules_priority ON error_rules(priority, id);
-- index idx_ev_expires
CREATE INDEX idx_ev_expires      ON email_verifications(expires_at);
-- index idx_ev_user
CREATE INDEX idx_ev_user         ON email_verifications(user_id);
-- index idx_ev_user_purpose
CREATE INDEX idx_ev_user_purpose ON email_verifications(user_id, purpose);
-- index idx_idempotency_created
CREATE INDEX idx_idempotency_created ON idempotency_keys(created_at);
-- index idx_ingress_lines_enabled
CREATE INDEX idx_ingress_lines_enabled ON ingress_lines (is_enabled, id);
-- index idx_ingress_lines_order
CREATE INDEX idx_ingress_lines_order ON ingress_lines (position, id);
-- index idx_invite_codes_created
CREATE INDEX idx_invite_codes_created ON invite_codes(created_at);
-- index idx_invite_codes_inviter
CREATE INDEX idx_invite_codes_inviter ON invite_codes(inviter_user_id);
-- index idx_invite_relations_inviter
CREATE INDEX idx_invite_relations_inviter ON invite_relations(inviter_user_id);
-- index idx_mail_outbox_due
CREATE INDEX idx_mail_outbox_due
    ON mail_outbox(status, next_attempt_at);
-- index idx_mail_templates_set
CREATE INDEX idx_mail_templates_set
    ON mail_templates(set_id);
-- index idx_mint_requests_status
CREATE INDEX idx_mint_requests_status
    ON admin_mint_requests(status, created_at);
-- index idx_mint_requests_target
CREATE INDEX idx_mint_requests_target
    ON admin_mint_requests(target_user_id, created_at);
-- index idx_model_vendor_rules_active
CREATE INDEX idx_model_vendor_rules_active ON model_vendor_rules(is_active, priority, id);
-- index idx_oauth_states_exp
CREATE INDEX idx_oauth_states_exp ON oauth_states(expires_at);
-- index idx_payment_providers_active
CREATE INDEX idx_payment_providers_active
    ON payment_providers(archived_at, sort_order, id);
-- index idx_payment_providers_kind_name
-- UNHEXBIUM W5(令⑤):部分唯一索引 —— 归档(软删)行让位,删后重建同名可成功。
CREATE UNIQUE INDEX idx_payment_providers_kind_name
    ON payment_providers(kind, name)
    WHERE archived_at IS NULL;
-- index idx_physical_models_instance_scope
CREATE INDEX idx_physical_models_instance_scope
    ON physical_models(channel_id, is_active, vendor_model_id);
-- index idx_physical_models_uid
CREATE UNIQUE INDEX idx_physical_models_uid ON physical_models(model_uid);
-- index idx_pm_vendor
CREATE UNIQUE INDEX idx_pm_vendor ON physical_models(channel_id, vendor_model_id);
-- index idx_price_sync_runs_source_time
CREATE INDEX idx_price_sync_runs_source_time
    ON price_sync_runs(source, started_at DESC);
-- index idx_provider_credentials_channel_credential
CREATE INDEX idx_provider_credentials_channel_credential ON provider_credentials(channel_credential_id);
-- index idx_provider_credentials_instance
CREATE INDEX idx_provider_credentials_instance ON provider_credentials(instance_id, id);
-- index idx_provider_credentials_owner
CREATE INDEX idx_provider_credentials_owner ON provider_credentials(submitter_user_id, id);
-- index idx_provider_credentials_uid
CREATE UNIQUE INDEX idx_provider_credentials_uid ON provider_credentials(credential_uid);
-- index idx_provider_instances_driver
CREATE INDEX idx_provider_instances_driver ON provider_instances(driver_name, display_name COLLATE NOCASE, id);
-- index idx_provider_instances_name
CREATE INDEX idx_provider_instances_name ON provider_instances(display_name COLLATE NOCASE, id);
-- index idx_provider_instances_uid
CREATE UNIQUE INDEX idx_provider_instances_uid ON provider_instances(instance_uid);
-- index idx_provider_instances_visibility
CREATE INDEX idx_provider_instances_visibility
    ON provider_instances(is_public, display_name COLLATE NOCASE, id);
-- index idx_receivables_ref
CREATE INDEX idx_receivables_ref ON platform_receivables (ref_kind, ref_id);
-- index idx_receivables_user_open
CREATE INDEX idx_receivables_user_open ON platform_receivables (user_id, status, id);
-- index idx_rollup_channel
CREATE INDEX idx_rollup_channel ON usage_rollup_hourly(channel_id, hour_ts);
-- index idx_rollup_cred
-- UNPENTPENTIUM_V1(WO-153 令①):凭证指标原以 credential_id 过滤却无前缀索引
-- (全扫 rollup 或回落明细),此处补足;physical_model 同因。
CREATE INDEX idx_rollup_cred    ON usage_rollup_hourly(credential_id, hour_ts);
-- index idx_rollup_hour
CREATE INDEX idx_rollup_hour    ON usage_rollup_hourly(hour_ts);
-- index idx_rollup_pm
CREATE INDEX idx_rollup_pm      ON usage_rollup_hourly(physical_model_id, hour_ts);
-- index idx_rollup_user
CREATE INDEX idx_rollup_user    ON usage_rollup_hourly(user_id, hour_ts);
-- index idx_rollup_vm
CREATE INDEX idx_rollup_vm      ON usage_rollup_hourly(virtual_model_id, hour_ts);
-- index idx_rollup_dim_hour
CREATE INDEX idx_rollup_dim_hour ON usage_rollup_dim_hourly(dim, hour_ts);
-- index idx_rollup_dim_user_hour
CREATE INDEX idx_rollup_dim_user_hour ON usage_rollup_dim_user_hourly(dim, hour_ts);
-- UNPENTSEPTIUM_V1(T2):调用度量轨镜像索引(读面主用;列同账务轨)
CREATE INDEX idx_call_rollup_channel ON usage_call_rollup_hourly(channel_id, hour_ts);
CREATE INDEX idx_call_rollup_cred    ON usage_call_rollup_hourly(credential_id, hour_ts);
CREATE INDEX idx_call_rollup_hour    ON usage_call_rollup_hourly(hour_ts);
CREATE INDEX idx_call_rollup_pm      ON usage_call_rollup_hourly(physical_model_id, hour_ts);
CREATE INDEX idx_call_rollup_user    ON usage_call_rollup_hourly(user_id, hour_ts);
CREATE INDEX idx_call_rollup_vm      ON usage_call_rollup_hourly(virtual_model_id, hour_ts);
CREATE INDEX idx_call_rollup_dim_hour ON usage_call_rollup_dim_hourly(dim, hour_ts);
CREATE INDEX idx_call_rollup_dim_user_hour ON usage_call_rollup_dim_user_hourly(dim, hour_ts);
-- index idx_routes_physical_active
CREATE INDEX idx_routes_physical_active
    ON virtual_model_routes(physical_model_id, is_active);
-- index idx_routing_decisions_created
CREATE INDEX idx_routing_decisions_created ON routing_decisions(created_at);
-- index idx_routing_decisions_request
CREATE INDEX idx_routing_decisions_request ON routing_decisions(request_id, id);
-- index idx_upstream_account_blocks_active
CREATE INDEX idx_upstream_account_blocks_active
    ON upstream_account_blocks(resolved_at, blocked_until);
-- index idx_upstream_account_blocks_key
CREATE UNIQUE INDEX idx_upstream_account_blocks_key
    ON upstream_account_blocks(channel_id, account_key);
-- index idx_upstream_oauth_flows_exp
CREATE INDEX idx_upstream_oauth_flows_exp ON upstream_oauth_flows(expires_at);
-- index idx_upstream_oauth_flows_state
CREATE INDEX idx_upstream_oauth_flows_state ON upstream_oauth_flows(state_hash);
-- index idx_virtual_models_publisher
CREATE INDEX idx_virtual_models_publisher ON virtual_models(publisher_user_id);
-- index idx_wallet_holds_open
CREATE INDEX idx_wallet_holds_open ON wallet_holds(state, expires_at);
-- index idx_wallet_holds_user
CREATE INDEX idx_wallet_holds_user ON wallet_holds(user_id, id DESC);
-- index idx_wallet_tx_kind_ref
CREATE INDEX idx_wallet_tx_kind_ref ON wallet_transactions(kind, ref_id);
-- index idx_wallet_tx_producer_income_ref
CREATE UNIQUE INDEX idx_wallet_tx_producer_income_ref
    ON wallet_transactions(ref_id) WHERE kind = 'producer_income';
-- index idx_wallet_tx_usage_ref
CREATE UNIQUE INDEX idx_wallet_tx_usage_ref
    ON wallet_transactions(ref_id) WHERE kind = 'usage';
-- index idx_wallet_tx_user
CREATE INDEX idx_wallet_tx_user ON wallet_transactions(user_id, id DESC);
-- index idx_wallet_tx_withdraw_ref
CREATE UNIQUE INDEX idx_wallet_tx_withdraw_ref
    ON wallet_transactions(ref_id) WHERE kind = 'withdraw';
-- index ix_ledger_accounts_owner
CREATE INDEX ix_ledger_accounts_owner
    ON ledger_accounts(owner_kind, owner_id, currency);
-- index ix_ledger_entries_account
CREATE INDEX ix_ledger_entries_account ON ledger_entries(account_id, id);
-- index ix_ledger_entries_txn
CREATE INDEX ix_ledger_entries_txn ON ledger_entries(txn_id);
-- index ix_ledger_txn_created
CREATE INDEX ix_ledger_txn_created ON ledger_transactions(created_at);
-- index ix_ledger_txn_ref
CREATE INDEX ix_ledger_txn_ref ON ledger_transactions(ref_type, ref_id);
-- index ix_ledger_txn_type
CREATE INDEX ix_ledger_txn_type ON ledger_transactions(txn_type, status);
-- index ix_settlement_outbox_due
CREATE INDEX ix_settlement_outbox_due
    ON settlement_outbox(status, next_attempt_at);
-- index ix_settlement_outbox_user
CREATE INDEX ix_settlement_outbox_user
    ON settlement_outbox(subject_user_id, status);
-- index ix_withdrawal_user
CREATE INDEX ix_withdrawal_user
    ON withdrawal_orders(user_id, requested_at DESC);
-- index payment_notify_attempts_created
CREATE INDEX payment_notify_attempts_created ON payment_notify_attempts(created_at);
-- index ux_ledger_accounts_code
CREATE UNIQUE INDEX ux_ledger_accounts_code
    ON ledger_accounts(code, currency, owner_kind, COALESCE(owner_id, ''));
-- index ux_withdrawal_active_user
CREATE UNIQUE INDEX ux_withdrawal_active_user
    ON withdrawal_orders(user_id) WHERE status = 'requested';
-- index wallet_topups_psp_trade
CREATE UNIQUE INDEX wallet_topups_psp_trade
    ON wallet_topups(provider_id, provider_trade_no) WHERE provider_trade_no IS NOT NULL;
-- index wallet_topups_status_expires
CREATE INDEX wallet_topups_status_expires ON wallet_topups(status, expires_at);
-- index wallet_topups_user_created
CREATE INDEX wallet_topups_user_created   ON wallet_topups(user_id, created_at DESC);
-- index idx_wallet_topups_pending_user
CREATE INDEX idx_wallet_topups_pending_user ON wallet_topups(user_id) WHERE status = 'pending';
-- index idx_archive_runs_table
CREATE INDEX idx_archive_runs_table ON archive_runs(table_name, id DESC);
-- trigger wallet_tx_no_delete
CREATE TRIGGER wallet_tx_no_delete
BEFORE DELETE ON wallet_transactions
WHEN EXISTS (SELECT 1 FROM users WHERE id = OLD.user_id)
BEGIN
    SELECT RAISE(ABORT, 'wallet_transactions is append-only');
END;
-- trigger wallet_tx_financial_immutable
CREATE TRIGGER wallet_tx_financial_immutable
BEFORE UPDATE ON wallet_transactions
WHEN NEW.user_id IS NOT OLD.user_id
  OR NEW.kind IS NOT OLD.kind
  OR NEW.amount_micros IS NOT OLD.amount_micros
  OR NEW.balance_after IS NOT OLD.balance_after
  OR NEW.ref_id IS NOT OLD.ref_id
  OR NEW.created_at IS NOT OLD.created_at
BEGIN
    SELECT RAISE(ABORT, 'wallet_transactions financial columns are append-only');
END;
-- trigger receivables_no_delete
CREATE TRIGGER receivables_no_delete
BEFORE DELETE ON platform_receivables
BEGIN
    SELECT RAISE(ABORT, 'platform_receivables is append-only (write-off = status flip, not DELETE)');
END;
-- trigger receivables_no_reassign
CREATE TRIGGER receivables_no_reassign
BEFORE UPDATE ON platform_receivables
WHEN OLD.user_id <> NEW.user_id OR OLD.amount_micros <> NEW.amount_micros
BEGIN
    SELECT RAISE(ABORT, 'platform_receivables ownership/amount is immutable');
END;
-- trigger trg_call_logs_identity_frozen
-- UNPENTSEPTIUM_V1(WO-155 D4/T3):record_type 后置改判退役 —— 类型在受理时定型,
-- 运行期不可变(own 不再是可改判的第三态;归属走 `credential_ownership`)。
CREATE TRIGGER trg_call_logs_identity_frozen BEFORE UPDATE ON call_logs
WHEN NEW.id IS NOT OLD.id OR NEW.request_id IS NOT OLD.request_id
    OR NEW.attempt_no IS NOT OLD.attempt_no
    OR NEW.started_at IS NOT OLD.started_at OR NEW.started_at_source IS NOT OLD.started_at_source
    OR NEW.record_type IS NOT OLD.record_type
BEGIN
    SELECT RAISE(ABORT, 'call lifecycle identity and start are immutable');
END;
-- trigger trg_call_logs_own_retired
-- T3:类型闭集在运行期收为两值(基线 CHECK 保留 'own' 仅为迁移期存量兼容)——
-- 任何新写 `record_type='own'` 一律拒收;归属改用 `credential_ownership`。
CREATE TRIGGER trg_call_logs_own_retired BEFORE INSERT ON call_logs
WHEN NEW.record_type = 'own'
BEGIN
    SELECT RAISE(ABORT, 'record_type=own retired; use credential_ownership');
END;
-- trigger trg_call_logs_rollup
-- UNPENTPENTIUM_V1(WO-153 令①):三型全收(consumption/production/own)。终态行才聚合
-- (status IS NOT NULL),故排队行与「先插入后改类型」路径不会双计。
CREATE TRIGGER trg_call_logs_rollup
AFTER INSERT ON call_logs
WHEN NEW.record_type = 'production' AND NEW.status IS NOT NULL
BEGIN
    INSERT INTO usage_rollup_hourly (hour_ts, user_id, api_key_id, virtual_model_id,
        channel_id, physical_model_id, credential_id, status, record_type, calls, prompt_tokens,
        completion_tokens, total_tokens, cached_tokens, cost_micros, payable_micros,
        client_error_calls, protection_rejected_calls, billing_error_calls,
        latency_ms_total, upstream_bytes, downstream_bytes)
    VALUES (NEW.created_at / 3600 * 3600, COALESCE(NEW.user_id, ''),
        COALESCE(NEW.api_key_id, 0), COALESCE(NEW.virtual_model_id, 0),
        COALESCE(NEW.channel_id, 0), COALESCE(NEW.physical_model_id, 0),
        COALESCE(NEW.credential_id, 0), NEW.status, NEW.record_type, 1,
        NEW.prompt_tokens, NEW.completion_tokens, NEW.total_tokens,
        NEW.cached_tokens, NEW.quote_micros, COALESCE(NEW.list_micros, 0),
        CASE WHEN NEW.status = 0 AND NEW.error_source IN ('client','offer','routing','driver') THEN 1 ELSE 0 END,
        CASE WHEN NEW.status = 0 AND NEW.error_source = 'platform'
                  AND NEW.error_code IN ('rate_limit_exceeded', 'quota_exceeded',
                      'concurrency_limit_exceeded', 'provider_capacity_exhausted',
                      'provider_credential_cooling') THEN 1 ELSE 0 END,
        CASE WHEN NEW.status = 0 AND NEW.error_code = 'upstream_billing'
             THEN 1 ELSE 0 END,
        COALESCE(NEW.latency_ms, 0),
        NEW.upstream_bytes, NEW.downstream_bytes)
    ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id,
        physical_model_id, credential_id, status, record_type) DO UPDATE SET
        calls = usage_rollup_hourly.calls + 1,
        prompt_tokens = usage_rollup_hourly.prompt_tokens + excluded.prompt_tokens,
        completion_tokens = usage_rollup_hourly.completion_tokens + excluded.completion_tokens,
        total_tokens = usage_rollup_hourly.total_tokens + excluded.total_tokens,
        cached_tokens = usage_rollup_hourly.cached_tokens + excluded.cached_tokens,
        cost_micros = usage_rollup_hourly.cost_micros + excluded.cost_micros,
        payable_micros = usage_rollup_hourly.payable_micros + excluded.payable_micros,
        client_error_calls = usage_rollup_hourly.client_error_calls + excluded.client_error_calls,
        protection_rejected_calls = usage_rollup_hourly.protection_rejected_calls
            + excluded.protection_rejected_calls,
        billing_error_calls = usage_rollup_hourly.billing_error_calls + excluded.billing_error_calls,
        latency_ms_total = usage_rollup_hourly.latency_ms_total + excluded.latency_ms_total,
        upstream_bytes = usage_rollup_hourly.upstream_bytes + excluded.upstream_bytes,
        downstream_bytes = usage_rollup_hourly.downstream_bytes + excluded.downstream_bytes;
END;
-- trigger trg_call_logs_rollup_finalize
CREATE TRIGGER trg_call_logs_rollup_finalize AFTER UPDATE ON call_logs
WHEN OLD.status IS NULL AND NEW.status IS NOT NULL
     AND NEW.record_type = 'production'
BEGIN
    INSERT INTO usage_rollup_hourly (hour_ts, user_id, api_key_id, virtual_model_id,
        channel_id, physical_model_id, credential_id, status, record_type, calls, prompt_tokens,
        completion_tokens, total_tokens, cached_tokens, cost_micros,
        client_error_calls, protection_rejected_calls, billing_error_calls,
        payable_micros, latency_ms_total, upstream_bytes, downstream_bytes)
    VALUES (NEW.created_at / 3600 * 3600, COALESCE(NEW.user_id, ''),
        COALESCE(NEW.api_key_id, 0), COALESCE(NEW.virtual_model_id, 0),
        COALESCE(NEW.channel_id, 0), COALESCE(NEW.physical_model_id, 0),
        COALESCE(NEW.credential_id, 0), NEW.status, NEW.record_type, 1,
        NEW.prompt_tokens, NEW.completion_tokens, NEW.total_tokens,
        NEW.cached_tokens, NEW.quote_micros,
        CASE WHEN NEW.status = 0 AND NEW.error_source IN ('client','offer','routing','driver') THEN 1 ELSE 0 END,
        CASE WHEN NEW.status = 0 AND NEW.error_source = 'platform'
                  AND NEW.error_code IN ('rate_limit_exceeded', 'quota_exceeded',
                      'concurrency_limit_exceeded', 'provider_capacity_exhausted',
                      'provider_credential_cooling') THEN 1 ELSE 0 END,
        CASE WHEN NEW.status = 0 AND NEW.error_code = 'upstream_billing'
             THEN 1 ELSE 0 END,
        COALESCE(NEW.list_micros, 0), COALESCE(NEW.latency_ms, 0),
        NEW.upstream_bytes, NEW.downstream_bytes)
    ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id,
        physical_model_id, credential_id, status, record_type) DO UPDATE SET
        calls = usage_rollup_hourly.calls + 1,
        prompt_tokens = usage_rollup_hourly.prompt_tokens + excluded.prompt_tokens,
        completion_tokens = usage_rollup_hourly.completion_tokens + excluded.completion_tokens,
        total_tokens = usage_rollup_hourly.total_tokens + excluded.total_tokens,
        cached_tokens = usage_rollup_hourly.cached_tokens + excluded.cached_tokens,
        cost_micros = usage_rollup_hourly.cost_micros + excluded.cost_micros,
        client_error_calls = usage_rollup_hourly.client_error_calls + excluded.client_error_calls,
        protection_rejected_calls = usage_rollup_hourly.protection_rejected_calls
            + excluded.protection_rejected_calls,
        billing_error_calls = usage_rollup_hourly.billing_error_calls + excluded.billing_error_calls,
        payable_micros = usage_rollup_hourly.payable_micros + excluded.payable_micros,
        latency_ms_total = usage_rollup_hourly.latency_ms_total + excluded.latency_ms_total,
        upstream_bytes = usage_rollup_hourly.upstream_bytes + excluded.upstream_bytes,
        downstream_bytes = usage_rollup_hourly.downstream_bytes + excluded.downstream_bytes;
END;
-- trigger trg_call_logs_call_rollup
-- UNPENTSEPTIUM_V1(WO-155 D3/T2):调用事实行(consumption/own)→ **调用度量轨**;
-- 主键无 record_type(类型不入统计键),record_type 仅作方向筛选的非键列。
CREATE TRIGGER trg_call_logs_call_rollup
AFTER INSERT ON call_logs
WHEN NEW.record_type = 'consumption' AND NEW.status IS NOT NULL
BEGIN
    INSERT INTO usage_call_rollup_hourly (hour_ts, user_id, api_key_id, virtual_model_id,
        channel_id, physical_model_id, credential_id, status, credential_ownership, calls, prompt_tokens,
        completion_tokens, total_tokens, cached_tokens, cost_micros, payable_micros,
        client_error_calls, protection_rejected_calls, billing_error_calls,
        latency_ms_total, upstream_bytes, downstream_bytes)
    VALUES (NEW.created_at / 3600 * 3600, COALESCE(NEW.user_id, ''),
        COALESCE(NEW.api_key_id, 0), COALESCE(NEW.virtual_model_id, 0),
        COALESCE(NEW.channel_id, 0), COALESCE(NEW.physical_model_id, 0),
        COALESCE(NEW.credential_id, 0), NEW.status, NEW.credential_ownership, 1,
        NEW.prompt_tokens, NEW.completion_tokens, NEW.total_tokens,
        NEW.cached_tokens, NEW.quote_micros, COALESCE(NEW.list_micros, 0),
        CASE WHEN NEW.status = 0 AND NEW.error_source IN ('client','offer','routing','driver') THEN 1 ELSE 0 END,
        CASE WHEN NEW.status = 0 AND NEW.error_source = 'platform'
                  AND NEW.error_code IN ('rate_limit_exceeded', 'quota_exceeded',
                      'concurrency_limit_exceeded', 'provider_capacity_exhausted',
                      'provider_credential_cooling') THEN 1 ELSE 0 END,
        CASE WHEN NEW.status = 0 AND NEW.error_code = 'upstream_billing'
             THEN 1 ELSE 0 END,
        COALESCE(NEW.latency_ms, 0),
        NEW.upstream_bytes, NEW.downstream_bytes)
    ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id,
        physical_model_id, credential_id, status) DO UPDATE SET
        credential_ownership = excluded.credential_ownership,
        calls = usage_call_rollup_hourly.calls + 1,
        prompt_tokens = usage_call_rollup_hourly.prompt_tokens + excluded.prompt_tokens,
        completion_tokens = usage_call_rollup_hourly.completion_tokens + excluded.completion_tokens,
        total_tokens = usage_call_rollup_hourly.total_tokens + excluded.total_tokens,
        cached_tokens = usage_call_rollup_hourly.cached_tokens + excluded.cached_tokens,
        cost_micros = usage_call_rollup_hourly.cost_micros + excluded.cost_micros,
        payable_micros = usage_call_rollup_hourly.payable_micros + excluded.payable_micros,
        client_error_calls = usage_call_rollup_hourly.client_error_calls + excluded.client_error_calls,
        protection_rejected_calls = usage_call_rollup_hourly.protection_rejected_calls
            + excluded.protection_rejected_calls,
        billing_error_calls = usage_call_rollup_hourly.billing_error_calls + excluded.billing_error_calls,
        latency_ms_total = usage_call_rollup_hourly.latency_ms_total + excluded.latency_ms_total,
        upstream_bytes = usage_call_rollup_hourly.upstream_bytes + excluded.upstream_bytes,
        downstream_bytes = usage_call_rollup_hourly.downstream_bytes + excluded.downstream_bytes;
END;
-- trigger trg_call_logs_call_rollup_finalize
CREATE TRIGGER trg_call_logs_call_rollup_finalize AFTER UPDATE ON call_logs
WHEN OLD.status IS NULL AND NEW.status IS NOT NULL
     AND NEW.record_type = 'consumption'
BEGIN
    INSERT INTO usage_call_rollup_hourly (hour_ts, user_id, api_key_id, virtual_model_id,
        channel_id, physical_model_id, credential_id, status, credential_ownership, calls, prompt_tokens,
        completion_tokens, total_tokens, cached_tokens, cost_micros,
        client_error_calls, protection_rejected_calls, billing_error_calls,
        payable_micros, latency_ms_total, upstream_bytes, downstream_bytes)
    VALUES (NEW.created_at / 3600 * 3600, COALESCE(NEW.user_id, ''),
        COALESCE(NEW.api_key_id, 0), COALESCE(NEW.virtual_model_id, 0),
        COALESCE(NEW.channel_id, 0), COALESCE(NEW.physical_model_id, 0),
        COALESCE(NEW.credential_id, 0), NEW.status, NEW.credential_ownership, 1,
        NEW.prompt_tokens, NEW.completion_tokens, NEW.total_tokens,
        NEW.cached_tokens, NEW.quote_micros,
        CASE WHEN NEW.status = 0 AND NEW.error_source IN ('client','offer','routing','driver') THEN 1 ELSE 0 END,
        CASE WHEN NEW.status = 0 AND NEW.error_source = 'platform'
                  AND NEW.error_code IN ('rate_limit_exceeded', 'quota_exceeded',
                      'concurrency_limit_exceeded', 'provider_capacity_exhausted',
                      'provider_credential_cooling') THEN 1 ELSE 0 END,
        CASE WHEN NEW.status = 0 AND NEW.error_code = 'upstream_billing'
             THEN 1 ELSE 0 END,
        COALESCE(NEW.list_micros, 0), COALESCE(NEW.latency_ms, 0),
        NEW.upstream_bytes, NEW.downstream_bytes)
    ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id,
        physical_model_id, credential_id, status) DO UPDATE SET
        credential_ownership = excluded.credential_ownership,
        calls = usage_call_rollup_hourly.calls + 1,
        prompt_tokens = usage_call_rollup_hourly.prompt_tokens + excluded.prompt_tokens,
        completion_tokens = usage_call_rollup_hourly.completion_tokens + excluded.completion_tokens,
        total_tokens = usage_call_rollup_hourly.total_tokens + excluded.total_tokens,
        cached_tokens = usage_call_rollup_hourly.cached_tokens + excluded.cached_tokens,
        cost_micros = usage_call_rollup_hourly.cost_micros + excluded.cost_micros,
        client_error_calls = usage_call_rollup_hourly.client_error_calls + excluded.client_error_calls,
        protection_rejected_calls = usage_call_rollup_hourly.protection_rejected_calls
            + excluded.protection_rejected_calls,
        billing_error_calls = usage_call_rollup_hourly.billing_error_calls + excluded.billing_error_calls,
        payable_micros = usage_call_rollup_hourly.payable_micros + excluded.payable_micros,
        latency_ms_total = usage_call_rollup_hourly.latency_ms_total + excluded.latency_ms_total,
        upstream_bytes = usage_call_rollup_hourly.upstream_bytes + excluded.upstream_bytes,
        downstream_bytes = usage_call_rollup_hourly.downstream_bytes + excluded.downstream_bytes;
END;
-- trigger trg_call_logs_settlement_projection_guard
-- CALL_LEDGER_DECOUPLE_V1: settlement status/reference/payer are a read-model
-- projection written once by the async settlement worker. They may only move
-- while the row is still `unsettled`; after projection they are immutable.
CREATE TRIGGER trg_call_logs_settlement_projection_guard BEFORE UPDATE ON call_logs
WHEN OLD.status IS NOT NULL AND OLD.settlement_status <> 'unsettled' AND (
    NEW.settlement_status IS NOT OLD.settlement_status
    OR NEW.settlement_ref IS NOT OLD.settlement_ref
    OR NEW.payer_kind IS NOT OLD.payer_kind
    OR NEW.payee_kind IS NOT OLD.payee_kind
)
BEGIN
    SELECT RAISE(ABORT, 'settlement projection is write-once after unsettled');
END;
-- trigger trg_call_logs_terminal_frozen
CREATE TRIGGER trg_call_logs_terminal_frozen BEFORE UPDATE ON call_logs
WHEN OLD.status IS NOT NULL AND (
    NEW.phase IS NOT OLD.phase OR NEW.status IS NOT OLD.status
    OR NEW.finished_at IS NOT OLD.finished_at OR NEW.created_at IS NOT OLD.created_at
    OR NEW.credential_ownership IS NOT OLD.credential_ownership
    OR NEW.prompt_tokens IS NOT OLD.prompt_tokens OR NEW.completion_tokens IS NOT OLD.completion_tokens
    OR NEW.total_tokens IS NOT OLD.total_tokens OR NEW.cached_tokens IS NOT OLD.cached_tokens
    OR NEW.cache_write_tokens IS NOT OLD.cache_write_tokens OR NEW.cache_write_1h_tokens IS NOT OLD.cache_write_1h_tokens
    OR NEW.reasoning_tokens IS NOT OLD.reasoning_tokens OR NEW.usage_estimated IS NOT OLD.usage_estimated
    OR NEW.list_micros IS NOT OLD.list_micros OR NEW.multiplier_ppm IS NOT OLD.multiplier_ppm
    OR NEW.quote_micros IS NOT OLD.quote_micros OR NEW.billing_mode IS NOT OLD.billing_mode
    OR NEW.rate_input_micros IS NOT OLD.rate_input_micros OR NEW.rate_output_micros IS NOT OLD.rate_output_micros
    OR NEW.rate_cache_read_micros IS NOT OLD.rate_cache_read_micros OR NEW.rate_cache_write_micros IS NOT OLD.rate_cache_write_micros
    OR NEW.price_version_id IS NOT OLD.price_version_id OR NEW.conversion_json IS NOT OLD.conversion_json
    OR NEW.latency_ms IS NOT OLD.latency_ms OR NEW.ttft_ms IS NOT OLD.ttft_ms OR NEW.duration_ms IS NOT OLD.duration_ms
    OR NEW.error_source IS NOT OLD.error_source OR NEW.error_code IS NOT OLD.error_code
    OR NEW.error_message IS NOT OLD.error_message OR NEW.upstream_status IS NOT OLD.upstream_status
    OR NEW.http_status IS NOT OLD.http_status OR NEW.upstream_detail IS NOT OLD.upstream_detail
    OR NEW.request_path IS NOT OLD.request_path OR NEW.client_ip IS NOT OLD.client_ip
    OR NEW.user_agent IS NOT OLD.user_agent OR NEW.upstream_request_id IS NOT OLD.upstream_request_id
    OR NEW.stream IS NOT OLD.stream OR NEW.reasoning_effort IS NOT OLD.reasoning_effort
    OR (NEW.user_id IS NOT OLD.user_id AND NEW.user_id IS NOT NULL)
    OR (NEW.api_key_id IS NOT OLD.api_key_id AND NEW.api_key_id IS NOT NULL)
    OR (NEW.virtual_model_id IS NOT OLD.virtual_model_id AND NEW.virtual_model_id IS NOT NULL)
    OR (NEW.physical_model_id IS NOT OLD.physical_model_id AND NEW.physical_model_id IS NOT NULL)
    OR (NEW.channel_id IS NOT OLD.channel_id AND NEW.channel_id IS NOT NULL)
    OR (NEW.credential_id IS NOT OLD.credential_id AND NEW.credential_id IS NOT NULL)
    OR (NEW.endpoint_id IS NOT OLD.endpoint_id AND NEW.endpoint_id IS NOT NULL)
    OR (NEW.caller_user_id IS NOT OLD.caller_user_id AND NEW.caller_user_id IS NOT NULL)
    OR (NEW.caller_api_key_id IS NOT OLD.caller_api_key_id AND NEW.caller_api_key_id IS NOT NULL)
    OR (NULLIF(OLD.vm_name_snapshot, '') IS NOT NULL AND NEW.vm_name_snapshot IS NOT OLD.vm_name_snapshot)
    OR (NULLIF(OLD.pm_name_snapshot, '') IS NOT NULL AND NEW.pm_name_snapshot IS NOT OLD.pm_name_snapshot)
    OR (NULLIF(OLD.channel_slug_snapshot, '') IS NOT NULL AND NEW.channel_slug_snapshot IS NOT OLD.channel_slug_snapshot)
    OR (NULLIF(OLD.credential_label_snapshot, '') IS NOT NULL AND NEW.credential_label_snapshot IS NOT OLD.credential_label_snapshot)
)
BEGIN
    SELECT RAISE(ABORT, 'terminal call facts are immutable');
END;
-- trigger trg_ledger_entries_no_delete
CREATE TRIGGER trg_ledger_entries_no_delete
BEFORE DELETE ON ledger_entries
BEGIN
    SELECT RAISE(ABORT, 'ledger_entries is append-only');
END;
-- trigger trg_ledger_entries_no_update
CREATE TRIGGER trg_ledger_entries_no_update
BEFORE UPDATE ON ledger_entries
BEGIN
    SELECT RAISE(ABORT, 'ledger_entries is append-only');
END;
-- trigger trg_ledger_tx_no_delete
CREATE TRIGGER trg_ledger_tx_no_delete
BEFORE DELETE ON ledger_transactions
BEGIN
    SELECT RAISE(ABORT, 'ledger_transactions is append-only');
END;
-- trigger trg_ledger_tx_no_update
CREATE TRIGGER trg_ledger_tx_no_update
BEFORE UPDATE ON ledger_transactions
BEGIN
    SELECT RAISE(ABORT, 'ledger_transactions is append-only');
END;
-- trigger trg_provider_credentials_submitter_immutable
CREATE TRIGGER trg_provider_credentials_submitter_immutable
BEFORE UPDATE OF submitter_user_id ON provider_credentials
WHEN NEW.submitter_user_id IS NOT NULL
     AND OLD.submitter_user_id IS NOT NEW.submitter_user_id
BEGIN
    SELECT RAISE(ABORT, 'provider_credentials.submitter_user_id is immutable');
END;
-- trigger trg_provider_credentials_ownership_insert
-- 凭证仅对提供商实例负责：密文行所属渠道必须与归属实例的渠道一致。
CREATE TRIGGER trg_provider_credentials_ownership_insert
BEFORE INSERT ON provider_credentials
WHEN (SELECT pi.channel_id FROM provider_instances pi WHERE pi.id = NEW.instance_id)
     IS NOT (SELECT cc.channel_id FROM channel_credentials cc WHERE cc.id = NEW.channel_credential_id)
BEGIN
    SELECT RAISE(ABORT, 'provider_credentials.instance_id does not own the channel credential');
END;
-- trigger trg_provider_credentials_ownership_update
CREATE TRIGGER trg_provider_credentials_ownership_update
BEFORE UPDATE OF instance_id, channel_credential_id ON provider_credentials
WHEN (SELECT pi.channel_id FROM provider_instances pi WHERE pi.id = NEW.instance_id)
     IS NOT (SELECT cc.channel_id FROM channel_credentials cc WHERE cc.id = NEW.channel_credential_id)
BEGIN
    SELECT RAISE(ABORT, 'provider_credentials.instance_id does not own the channel credential');
END;
COMMIT;
