-- CURIUM_V1 D7(CU-15):错误契约登记簿**唯一种子** —— 启动期全量重建(DELETE+INSERT)。
-- 本文件 = 登记簿的唯一声明面,与 error.rs 构造器构成 parity 的双独立输入互证;
-- 行形态与历史迁移逐字节同构(11 列,解析器按位置匹配,禁改列序)。
-- 历史 088…122 迁移保留为已应用史;后续增改 = 改本文件,零新迁移。
-- 表为代码派生物:启动重建后状态改判/死行清算自动收敛,禁手工改库。
DELETE FROM error_registry;
INSERT INTO error_registry
    (code, http_status, http_status_alts, allowed_sources, message_template,
     passthrough_upstream, is_protection, is_active, derivation, sites, created_at)
VALUES
    ('request_timeout', 504, NULL, 'platform', NULL, 0, 0, 1, 'status_code', 1, '2026-11-10T00:00:00Z'),
    ('call_lifecycle_failed', 500, NULL, 'platform', NULL, 0, 0, 1, 'status_code', 1, '2026-11-10T00:00:00Z'),
    ('upstream_stream_incomplete', NULL, NULL, 'upstream', NULL, 0, 0, 1, 'stream', 10, '2026-11-10T00:00:00Z'),
    ('invalid_credential_weight', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-12-21T00:00:00Z'),
    ('invalid_route_order', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-12-21T00:00:00Z'),
    ('content_policy_violation', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'dynamic', 1, '2026-12-27T00:00:00Z'),
    ('invalid_security_fence_config', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-12-27T00:00:00Z'),
    ('route_ineligible', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-12-27T00:00:00Z'),
    ('provider_capacity_exhausted', 429, NULL, 'platform', NULL, 0, 1, 1, 'ctor', 1, '2026-11-09T00:00:00Z'),
    ('provider_credential_cooling', 429, NULL, 'platform', NULL, 0, 1, 1, 'ctor', 1, '2026-11-09T00:00:00Z'),
    ('analytics_disabled', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('proxy_not_supported', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-03T00:00:00Z'),
    ('proxy_url_invalid', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-03T00:00:00Z'),
    ('balance_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, '2026-10-28T00:00:00Z'),
    ('claim_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-11-20T00:00:00Z'),
    ('batch_invalid_id', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('batch_limit_exceeded', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, '2026-10-28T00:00:00Z'),
    ('batch_op_rejected', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, '2026-10-28T00:00:00Z'),
    ('builtin_endpoint_last_active', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('catalog_import_failed', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('catalog_no_endpoint', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('catalog_sync_failed', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('catalog_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('channel_id_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('channel_credential_requires_instance', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-12-12T00:00:00Z'),
    ('client_whitelist_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('credential_auth_method_unsupported', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, '2026-10-28T00:00:00Z'),
    ('credential_batch_rejected', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('credential_field_invalid', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('credential_field_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('credential_field_unknown', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('credential_kind_not_allowed', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('credential_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('credential_not_oauth', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('credential_not_set', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('credential_required', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, '2026-10-28T00:00:00Z'),
    ('credential_secret_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('credential_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('credential_validation_failed', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('cycle_not_offered', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('db_busy', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-10-28T00:00:00Z'),
    ('db_constraint', 500, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-10-28T00:00:00Z'),
    ('db_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-10-28T00:00:00Z'),
    ('driver_build_request', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('proxy_misconfigured', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-12-21T00:00:00Z'),
    ('proxy_unsupported', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-12-21T00:00:00Z'),
    ('driver_unavailable', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-10-28T00:00:00Z'),
    ('driver_unsupported', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('email_disabled', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('email_not_configured', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('email_send_failed', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('email_taken', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('email_verification_requires_email', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('endpoint_batch_rejected', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('endpoint_leg_unavailable', 409, '503', 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 3, '2026-10-28T00:00:00Z'),
    ('endpoints_conflict_base_url', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('endpoints_update_unsupported', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('free_multiplier_must_be_zero', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-11-05T00:00:00Z'),
    ('idempotency_key_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 5, '2026-10-28T00:00:00Z'),
    ('idempotency_key_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('ingress_line_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('initial_admin_required', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('instance_base_url_required', 400, '422', 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 4, '2026-10-28T00:00:00Z'),
    ('instance_private', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, '2026-10-28T00:00:00Z'),
    ('instance_driver_immutable', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('instance_driver_unknown', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 4, '2026-10-28T00:00:00Z'),
    ('instance_model_scope_violation', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 2, '2026-10-28T00:00:00Z'),
    ('instance_slug_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('insufficient_balance', 402, '400', 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 3, '2026-10-28T00:00:00Z'),
    ('internal_error', 500, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'helper', 2, '2026-10-28T00:00:00Z'),
    ('invalid_account_key', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_allowed_source', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_amount', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, '2026-10-28T00:00:00Z'),
    ('invalid_analytics_granularity', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_analytics_granularity_range', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_analytics_metric', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_api_key', 401, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'helper+none', 3, '2026-10-28T00:00:00Z'),
    ('invalid_api_key_prefix', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_brand_color', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('driver_website_invalid', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-06T00:00:00Z'),
    ('invalid_brand_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_catalog_bind', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_embeddings_request', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-29T00:00:00Z'),
    ('invalid_video_request', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-12-04T00:00:00Z'),
    ('invalid_credential_batch', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_key_batch', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-11-10T00:00:00Z'),
    ('invalid_catalog_view', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_catalog_window', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-18T00:00:00Z'),
    ('invalid_analytics_days', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-12-06T00:00:00Z'),
    ('invalid_instance_model_batch', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_client_whitelist_display', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_client_whitelist_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_direction', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_email_domain_policy', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_error_message', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('invalid_failure_class', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_gemini_path', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_ingress_line', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_ingress_line_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_ingress_line_order', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_instance_config', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_jwt_ttl', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_mail_locale', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, '2026-10-28T00:00:00Z'),
    ('invalid_mail_outbox_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_mail_purpose', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 5, '2026-10-28T00:00:00Z'),
    ('invalid_mail_sender', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 6, '2026-10-28T00:00:00Z'),
    ('invalid_mail_template', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_mail_template_set', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_mail_theme', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-10-28T00:00:00Z'),
    ('invalid_marketplace_meta', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_match_pattern', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_memo', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-10-28T00:00:00Z'),
    ('invalid_model_tier', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_new_secret', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_oauth_config', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_oauth_provider', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-10-28T00:00:00Z'),
    ('invalid_oauth_provider_icon', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_override_field', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_password', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_password_policy', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-10-28T00:00:00Z'),
    ('invalid_payment_purpose', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_policy_kind', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_price', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_pricing_mode', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_protocol', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 3, '2026-10-28T00:00:00Z'),
    ('invalid_rate_limit', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_rejection_reason', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_request', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_reserved_group', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_setting_range', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_site_avatar_url', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_redeem_code_url', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-07T00:00:00Z'),
    ('invalid_redeem_code_note', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-07T00:00:00Z'),
    ('invalid_announcement', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-09T00:00:00Z'),
    ('announcement_already_published', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-09T00:00:00Z'),
    ('announcement_not_published', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-09T00:00:00Z'),
    ('invalid_community_groups', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-09T00:00:00Z'),
    ('invalid_instance_id', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-09T00:00:00Z'),
    ('instance_id_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-09T00:00:00Z'),
    ('invalid_stable_code', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_timeout_setting', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_trusted_proxy_cidr', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_ua_pattern', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_usage_group_by', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_usage_range', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-10-28T00:00:00Z'),
    ('invalid_usage_source', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_usage_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_username', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-10-28T00:00:00Z'),
    ('invalid_username_policy', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, '2026-10-28T00:00:00Z'),
    ('invalid_vendor_rule_display', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_vendor_rule_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_verification_setting', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invalid_withdrawal_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invite_already_used', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invite_disabled', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invite_exhausted', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invite_expired', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invite_invalid', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('invite_self', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('mail_template_set_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('model_inactive', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('model_no_embedding_route', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-29T00:00:00Z'),
    ('model_no_image_route', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('modality_unsupported', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-29T00:00:00Z'),
    ('model_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'helper', 2, '2026-10-28T00:00:00Z'),
    ('model_test_only', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('model_vendor_rule_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('model_withdrawn', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('no_available_upstream', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 3, '2026-10-28T00:00:00Z'),
    ('no_physical_models_routed', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'none+status_code', 2, '2026-10-28T00:00:00Z'),
    ('oauth_level_gate_unsupported', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('oauth_provider_builtin_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('oauth_provider_incomplete', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('old_secret_mismatch', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('payment_amount_out_of_range', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, '2026-10-28T00:00:00Z'),
    ('payment_fx_unconfigured', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('payment_gateway_unavailable', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('payment_invalid_asset', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-11-29T00:00:00Z'),
    ('payment_invalid_currency', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-11-29T00:00:00Z'),
    ('payment_invalid_provider', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 6, '2026-10-28T00:00:00Z'),
    ('payment_manual_confirm_required', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('payment_notify_amount_mismatch', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('payment_notify_bad_state', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, '2026-10-28T00:00:00Z'),
    ('payment_order_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 5, '2026-10-28T00:00:00Z'),
    ('payment_origin_unresolved', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('payment_probe_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 4, '2026-10-28T00:00:00Z'),
    ('payment_provider_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('payment_provider_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 7, '2026-10-28T00:00:00Z'),
    ('payment_provider_unavailable', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_payment_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-27T00:00:00Z'),
    ('invalid_user_agent', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-28T00:00:00Z'),
    ('tls_verify_unsupported', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-28T00:00:00Z'),
    ('ua_strategy_unsupported', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-28T00:00:00Z'),
    ('payment_daily_limit_exceeded', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-27T00:00:00Z'),
    ('payment_order_limit_reached', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-27T00:00:00Z'),
    ('payment_order_not_cancellable', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-27T00:00:00Z'),
    ('payment_order_terminal_failure', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-27T00:00:00Z'),
    ('payment_reconcile_unavailable', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('payment_rejected_by_gateway', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('payment_response_unrecognized', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 3, '2026-10-28T00:00:00Z'),
    ('payment_secret_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, '2026-10-28T00:00:00Z'),
    ('physical_model_anchor_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, '2026-10-28T00:00:00Z'),
    ('physical_model_metadata_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-29T00:00:00Z'),
    ('physical_model_name_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('physical_model_pricing_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('physical_model_protocol_readonly', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('physical_model_vendor_id_immutable', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('price_sync_failed', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('probe_no_endpoint', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('protocol_disabled', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 5, '2026-10-28T00:00:00Z'),
    ('protocol_not_supported_by_model', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('protocol_not_supported_by_vendor', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('provider_instance_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 3, '2026-10-28T00:00:00Z'),
    ('purchase_price_exceeds_sale', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-29T00:00:00Z'),
    ('rate_limit_exceeded', 429, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 1, 1, 'none+status_code', 3, '2026-10-28T00:00:00Z'),
    ('redeem_inactive', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('redeem_invalid', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 2, '2026-10-28T00:00:00Z'),
    ('redeem_used', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('reserved_group_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('reserved_name_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('route_duplicate', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('route_target_ambiguous', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('route_target_missing', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('secret_rotation_failed', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('secret_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor+status_code', 9, '2026-10-28T00:00:00Z'),
    ('theme_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('too_many_ingress_lines', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('topup_disabled', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('upstream_catalog_unavailable', NULL, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'dynamic', 1, '2026-10-28T00:00:00Z'),
    ('upstream_envelope_unrecognized', NULL, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'dynamic', 1, '2026-10-28T00:00:00Z'),
    ('upstream_error', NULL, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'dynamic', 2, '2026-10-28T00:00:00Z'),
    ('upstream_billing', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-11-12T00:00:00Z'),
    ('upstream_quota_exhausted', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-11-19T00:00:00Z'),
    ('topup_enable_requires_provider', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-19T00:00:00Z'),
    ('topup_provider_missing', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-19T00:00:00Z'),
    ('invalid_payload', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-11-12T00:00:00Z'),
    ('unsupported_parameter', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'declared', 1, '2026-11-12T00:00:00Z'),
    ('upstream_oauth_denied', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('upstream_oauth_flow_expired', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('upstream_oauth_provider_mismatch', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('upstream_oauth_provider_unknown', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('upstream_oauth_refresh_rejected', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('upstream_oauth_refresh_unsupported', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('upstream_oauth_sms_phone_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('upstream_oauth_sms_password_required', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-12-12T00:00:00Z'),
    ('upstream_oauth_state_invalid', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 3, '2026-10-28T00:00:00Z'),
    ('upstream_stream_too_large', NULL, NULL, 'upstream', NULL, 0, 0, 1, 'stream', 4, '2026-12-05T00:00:00Z'),
    ('upstream_parse', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('upstream_transport', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'field+status_code', 2, '2026-10-28T00:00:00Z'),
    ('upstream_unavailable', 502, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'helper', 2, '2026-10-28T00:00:00Z'),
    ('username_taken', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('virtual_model_name_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-10-28T00:00:00Z'),
    ('withdraw_disabled', 403, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('withdrawal_active_exists', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-28T00:00:00Z'),
    ('withdrawal_already_decided', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('withdrawal_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-10-28T00:00:00Z'),
    ('invalid_mint_status', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-30T00:00:00Z'),
    ('mint_daily_cap_exceeded', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-30T00:00:00Z'),
    ('mint_request_already_decided', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-30T00:00:00Z'),
    ('mint_self_approval_forbidden', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-10-30T00:00:00Z'),
    ('metrics_forbidden', 403, NULL, 'platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-22T00:00:00Z'),
    ('backup_failed', 500, NULL, 'platform', NULL, 1, 0, 1, 'status_code', 1, '2026-11-19T00:00:00Z'),
    ('email_domain_rule_conflict', 409, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-22T00:00:00Z'),
    ('invalid_email_rule_display', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-22T00:00:00Z'),
    ('invalid_email_rule_name', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-22T00:00:00Z'),
    ('invalid_email_rule_pattern', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-11-22T00:00:00Z'),
    ('user_wallet_not_empty', 422, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'status_code', 1, '2026-11-29T00:00:00Z'),
    ('video_not_completed', 400, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-12-04T00:00:00Z'),
    ('video_not_found', 404, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 1, '2026-12-04T00:00:00Z'),
    ('video_route_unavailable', 503, NULL, 'client,offer,routing,driver,upstream,platform', NULL, 1, 0, 1, 'ctor', 2, '2026-12-04T00:00:00Z')
ON CONFLICT(code) DO NOTHING;

-- WO-162(UNHEXPENTIUM 令①③):奖励中心与绑定令牌域 12 码 ⇒ 274→286。
INSERT INTO error_registry
    (code, http_status, http_status_alts, allowed_sources, message_template,
     passthrough_upstream, is_protection, is_active, derivation, sites, created_at)
VALUES
    ('invalid_reward_config', 422, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-11-30T00:00:00Z'),
    ('invalid_model', 400, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('binding_token_missing', 404, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('oauth_binding_reauth_required', 409, '503', 'platform', NULL, 0, 0, 1, 'ctor', 4, '2026-12-12T00:00:00Z'),
    ('binding_token_unreadable', 500, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('reward_already_claimed', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-11-30T00:00:00Z'),
    ('reward_daily_limit_reached', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-01T00:00:00Z'),
    ('quota_card_not_found', 404, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('marketing_code_conflict', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('reward_star_check_failed', 502, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-11-30T00:00:00Z'),
    ('reward_activity_disabled', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('reward_activity_not_found', 404, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('reward_activity_not_started', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('reward_activity_ended', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('reward_task_not_met', 422, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('gift_in_use', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('task_in_use', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('reward_total_limit_reached', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-08T00:00:00Z'),
    ('reward_per_user_limit_reached', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-08T00:00:00Z'),
    ('legal_not_enabled', 404, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-01T00:00:00Z'),
    ('invalid_footer_tagline', 400, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-11-30T00:00:00Z'),
    ('invalid_footer_links', 400, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-11-30T00:00:00Z'),
    ('invalid_footer_legal', 400, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-11-30T00:00:00Z'),
    ('gift_not_found', 404, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('gift_disabled', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('gift_kind_unsupported', 422, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('marketing_not_found', 404, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('invalid_config', 400, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    ('redeem_expired', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-13T00:00:00Z'),
    -- T3(MIGRATION_LEDGER_V1 附带):营销外键引用冲突 = 业务可达 409,非 500。
    ('marketing_ref_conflict', 409, NULL, 'platform', NULL, 0, 0, 1, 'ctor', 1, '2026-12-14T00:00:00Z')
ON CONFLICT(code) DO NOTHING;

-- ── 终检:码面覆盖必须等于出稿时的码数(漏行 = 本缺陷,强制失败;
--    NOBELIUM_V1 D3:+physical_model_metadata_readonly;
--    -invalid_price_reference / -invalid_instance_model_context_window(随上游零参数退役)
--    ⇒ 231→230;LAWRENCIUM_V1 D6 -free_model_price_must_be_zero ⇒ 230→229;D8 +mint_* 三码 + invalid_mint_status ⇒ 229→233;
--    BOHRIUM_V1 D5/D7 +proxy_not_supported / +proxy_url_invalid(代理面) / +upstream_oauth_exchange_failed(OAuth 兑换面) ⇒ 233→236;
--    ROENTGENIUM_V1 TG07 +free_multiplier_must_be_zero(免费档售出倍率仅 0;迁移 140) ⇒ 236→237;
--    COPERNICIUM_V1 S02 G1-T2 +driver_website_invalid(驱动官网覆写形态非法;迁移 143) ⇒ 237→238)
--    MOSCOVIUM_V1 D7 +invalid_redeem_code_url/invalid_redeem_code_note(兑换码获取地址/说明形态非法) ⇒ 238→240;
--    WO-119 令②⑥ -instance_has_dependents(删除守卫退役) / +公告三码 +群组一码 +实例 ID 两码 ⇒ 240→245)──────
-- COPERNICIUM S05 +两枚实例供给码 ⇒ 245→247，声明与启动守卫同批等值。
-- WO-120 令④⑦ +invalid_key_batch（密钥批量）/ -builtin_protected /
--   -model_vendor_rule_builtin（内置行删除闸退役）⇒ 247→246。
-- WO-121 +call_lifecycle_failed / +upstream_stream_incomplete / +request_timeout ⇒ 246→249。
-- UNBIQUADIUM_V1 D7 +invalid_redeem_max_uses(兑换码可兑次数上限形态非法)⇒ 249→250。
-- UNBIQUADIUM_V1 D8 +upstream_invalid_response / +authentication_required(doubao 并仓带回的
--   两枚驱动级稳定码:私有 SSE 协议错误 / 媒体腿缺 Cookie 会话)⇒ 250→252。
CREATE TEMP TABLE _tmp_error_registry_guard (ok INTEGER NOT NULL CHECK (ok = 1));
INSERT INTO _tmp_error_registry_guard (ok)
-- UNBITRIUM_V1 D4 +upstream_billing / +invalid_payload / +unsupported_parameter
--   (网关自有类别码面:余额态 / 请求被拒 / 参数不受支持)⇒ 252→255。
-- WO-127 批4 U4-2(令⑥) -alias_collision / -model_alias_unresolved(别名退役)⇒ 255→253。
-- WO-127 批5 U5-1(令⑦) -invalid_price_source(统一同步器入口替代价格源专码)⇒ 253→252。
-- UNTRITRIUM_V1 D1(WO-131 令①⑤) +platform_insufficient_backing(平台备付守恒拒绝码)⇒ 252→253。
-- UNTRIPENTIUM_V1(133次令⑤) +invalid_catalog_window(目录指标窗入参越界码)⇒ 253→254。
-- UNTRIHEXIUM_V1(134次令⑬) +upstream_quota_exhausted(上游配额耗尽单列码;opencode
--   免费档 429 FreeUsageLimitError 取证归因)⇒ 254→255。
-- UNTRIHEXIUM_V1(134次令②) +topup_enable_requires_provider(422 启用互锁) /
--   +topup_provider_missing(403 建单防御复查)⇒ 255→257。
-- UNTRISEPTIUM_V1(135次令⑩) +backup_failed(本地 DB 备份运维失败 500 码;
--   替代误用 502 upstream_unavailable —— 「上游服务暂时不可用」掩盖真根因)⇒ 257→258。
-- UNQUADNILIUM_V1(138次令②) +claim_unsupported(领取额度能力未声明 409 码;
--   用户/管理两面 claim 端点能力位)⇒ 258→259。
-- UNQUADUNIUM_V1(139次令④) +4 邮箱识别规则码(400×3 + 409 冲突)⇒ 259→263。
-- UNQUADBIUM_V1(140次令④) +metrics_forbidden(指标面 403 稳定码;裸 {error} 信封退役)⇒ 263→264。
-- UNPENTPENTIUM_V1(153次令②) −payment_disabled(收款总闸退役;充值闸单数化后该码零生产者)⇒ 264→263。
-- UNPENTOCTIUM_V1(156次令①) +5 支付风控码 ⇒ 263→268;WO-156 D8/D9 +3 传输/UA 码 ⇒ 268→271;限流两腿复用 `rate_limit_exceeded`。
-- WO-164: +2 奖励库存/日限码 +1 法务未启用码 ⇒ 289→292。
-- WO-165(令⑤⑦⑨): +7 任务/投放时间窗与门槛未过码 ⇒ 292→299。
-- WO-166(令③): +2 奖励项/门槛占用守卫码 ⇒ 299→301。
-- 私有驱动退场:移除 11 枚仅由已删驱动产生的死码 ⇒ 300→289。
-- ALLMODAL: +4 OpenAI Videos 稳定码(invalid_video_request / video_not_completed /
--   video_not_found / video_route_unavailable)⇒ 289→293。
-- RHENIUM_V1: +upstream_stream_too_large(流内记录超界,502 语义)⇒ 293→294。
-- MAGNESIUM_V1 D5: +invalid_analytics_days(用户分析窗口闭集外;400)⇒ 294→295。
-- OGANESSON_V1 T4.1: +proxy_misconfigured(代理 fail-closed 稳定码)⇒ 295→296。
-- OGANESSON_V1 T3.1: -routing_policy_conflict(注册表退役;模型/渠道行上的策略列替代)
--   +invalid_route_order / +invalid_credential_weight(策略与调度写入口校验码)⇒ 294→295。
-- v25(营销 T3): +reward_total_limit_reached / +reward_per_user_limit_reached
--   (任务/投放全局与单用户终身上限;409)⇒ 295→297。
-- 2026-12-12: +channel_credential_requires_instance / +upstream_oauth_sms_password_required
--   / +oauth_binding_reauth_required，−last_routable_leg / −oauth_binding_token_invalid ⇒ 297→298。
-- 2026-12-13 promotion/session: gift/task/activity/code codes replace the retired
-- reward item/gate/task/drop and redeem-admin codes ⇒ 298→294。
-- 2026-12-14 T3(MIGRATION_LEDGER_V1): +marketing_ref_conflict(营销外键引用冲突;409)⇒ 294→295。
SELECT (SELECT COUNT(*) FROM error_registry) = 300;
DROP TABLE _tmp_error_registry_guard;
