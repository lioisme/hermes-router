-- 2026-12-12: rollup 的 client_error_calls 判据统一为责任域
-- (error_source IN client/offer/routing/driver)，不再按上游 4xx 状态区间扣除。
-- 四枚触发器逐字重建；基线同批等值。

DROP TRIGGER IF EXISTS trg_call_logs_rollup;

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

DROP TRIGGER IF EXISTS trg_call_logs_rollup_finalize;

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

DROP TRIGGER IF EXISTS trg_call_logs_call_rollup;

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

DROP TRIGGER IF EXISTS trg_call_logs_call_rollup_finalize;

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
