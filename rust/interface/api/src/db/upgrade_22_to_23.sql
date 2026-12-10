-- GZIP_METRIC_RETIRE_V1 · schema generation 22 → 23.
-- One-shot manual migration: run `hermes-router migrate`.
-- The theoretical GZIP savings column was never a socket measurement; it is
-- removed end-to-end. Only the real upstream/downstream byte counters remain.
-- call_logs is rebuilt (not ALTER DROP) so the stored DDL stays byte-identical
-- to the baseline and the fail-closed schema parity gate accepts it.
PRAGMA foreign_keys = OFF;
BEGIN;
CREATE TABLE "call_logs_v23_new" (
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
INSERT INTO "call_logs_v23_new" (id, request_id, record_type, attempt_no, phase, status, started_at, started_at_source, finished_at, endpoint_id, user_id, api_key_id, virtual_model_id, physical_model_id, prompt_tokens, completion_tokens, total_tokens, cached_tokens, list_micros, multiplier_ppm, quote_micros, latency_ms, error_message, created_at, client_ip, channel_id, credential_id, ttft_ms, duration_ms, error_code, error_source, upstream_status, usage_estimated, user_agent, upstream_request_id, request_path, stream, reasoning_effort, billing_mode, upstream_detail, rate_input_micros, rate_output_micros, rate_cache_read_micros, rate_cache_write_micros, reasoning_tokens, conversion_json, cache_write_tokens, cache_write_1h_tokens, payer_kind, payee_kind, settlement_status, price_version_id, http_status, caller_user_id, caller_api_key_id, vm_name_snapshot, pm_name_snapshot, channel_slug_snapshot, credential_label_snapshot, settlement_ref, upstream_path, upstream_bytes, downstream_bytes, credential_ownership) SELECT id, request_id, record_type, attempt_no, phase, status, started_at, started_at_source, finished_at, endpoint_id, user_id, api_key_id, virtual_model_id, physical_model_id, prompt_tokens, completion_tokens, total_tokens, cached_tokens, list_micros, multiplier_ppm, quote_micros, latency_ms, error_message, created_at, client_ip, channel_id, credential_id, ttft_ms, duration_ms, error_code, error_source, upstream_status, usage_estimated, user_agent, upstream_request_id, request_path, stream, reasoning_effort, billing_mode, upstream_detail, rate_input_micros, rate_output_micros, rate_cache_read_micros, rate_cache_write_micros, reasoning_tokens, conversion_json, cache_write_tokens, cache_write_1h_tokens, payer_kind, payee_kind, settlement_status, price_version_id, http_status, caller_user_id, caller_api_key_id, vm_name_snapshot, pm_name_snapshot, channel_slug_snapshot, credential_label_snapshot, settlement_ref, upstream_path, upstream_bytes, downstream_bytes, credential_ownership FROM call_logs;
DROP TABLE call_logs;
ALTER TABLE "call_logs_v23_new" RENAME TO "call_logs";
CREATE INDEX idx_call_logs_created_at ON call_logs(created_at);
CREATE INDEX idx_call_logs_settlement_ref ON call_logs(settlement_ref) WHERE settlement_ref IS NOT NULL;
CREATE INDEX idx_call_logs_settlement_ref_user ON call_logs(settlement_ref, user_id);
CREATE INDEX idx_cl_active ON call_logs(started_at, id) WHERE status IS NULL;
CREATE INDEX idx_cl_apikey_ts ON call_logs(api_key_id, started_at, id);
CREATE INDEX idx_cl_channel_ts ON call_logs(channel_id, started_at, id);
CREATE UNIQUE INDEX idx_cl_consumption_request ON call_logs(request_id) WHERE record_type = 'consumption';
CREATE INDEX idx_cl_cred_ts ON call_logs(credential_id, started_at, id);
CREATE INDEX idx_cl_pm_ts ON call_logs(physical_model_id, started_at, id);
CREATE INDEX idx_cl_started ON call_logs(started_at, id);
CREATE INDEX idx_cl_status_ts ON call_logs(status, started_at, id);
CREATE INDEX idx_cl_ts ON call_logs(created_at);
CREATE INDEX idx_cl_type_ts ON call_logs(record_type, started_at, id);
CREATE INDEX idx_cl_user_ts ON call_logs(user_id, started_at, id);
CREATE INDEX idx_cl_user_type_ts ON call_logs(user_id, record_type, started_at, id);
CREATE INDEX idx_cl_vm_ts ON call_logs(virtual_model_id, started_at, id);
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
        CASE WHEN NEW.status = 0 AND (NEW.error_source IN ('client','offer','routing','driver') OR (NEW.error_source = 'upstream' AND NEW.http_status BETWEEN 400 AND 499 AND COALESCE(NEW.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END,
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
        CASE WHEN NEW.status = 0 AND (NEW.error_source IN ('client','offer','routing','driver') OR (NEW.error_source = 'upstream' AND NEW.http_status BETWEEN 400 AND 499 AND COALESCE(NEW.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END,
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
CREATE TRIGGER trg_call_logs_identity_frozen BEFORE UPDATE ON call_logs
WHEN NEW.id IS NOT OLD.id OR NEW.request_id IS NOT OLD.request_id
    OR NEW.attempt_no IS NOT OLD.attempt_no
    OR NEW.started_at IS NOT OLD.started_at OR NEW.started_at_source IS NOT OLD.started_at_source
    OR NEW.record_type IS NOT OLD.record_type
BEGIN
    SELECT RAISE(ABORT, 'call lifecycle identity and start are immutable');
END;
CREATE TRIGGER trg_call_logs_own_retired BEFORE INSERT ON call_logs
WHEN NEW.record_type = 'own'
BEGIN
    SELECT RAISE(ABORT, 'record_type=own retired; use credential_ownership');
END;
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
        CASE WHEN NEW.status = 0 AND (NEW.error_source IN ('client','offer','routing','driver') OR (NEW.error_source = 'upstream' AND NEW.http_status BETWEEN 400 AND 499 AND COALESCE(NEW.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END,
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
        CASE WHEN NEW.status = 0 AND (NEW.error_source IN ('client','offer','routing','driver') OR (NEW.error_source = 'upstream' AND NEW.http_status BETWEEN 400 AND 499 AND COALESCE(NEW.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END,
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
ALTER TABLE usage_rollup_hourly DROP COLUMN downstream_gz_bytes;
ALTER TABLE usage_rollup_dim_hourly DROP COLUMN downstream_gz_bytes;
ALTER TABLE usage_call_rollup_hourly DROP COLUMN downstream_gz_bytes;
ALTER TABLE usage_call_rollup_dim_hourly DROP COLUMN downstream_gz_bytes;

COMMIT;
