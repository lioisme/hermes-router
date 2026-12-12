/**
 * 系统设置键名单源(HORIZON_V1 D5,REQ-03 / NM-35)。
 *
 * 键名字面量只在本文件出现一次:卡片描述表、单键 PATCH 工厂、`bounds` 查表与
 * 文案插值一律经 `SETTINGS_KEYS`,禁散落字符串(键改名 = 编译器走完三端)。
 * 域值(min/max/default)的事实源在 Rust(`db::settings::GATEWAY_NUMERIC_BOUNDS`
 * ∪ `hermes_router_account::settings::NUMERIC_BOUNDS`),经 `GET /admin/settings`
 * 的 `bounds` 快照下发 —— 前端词典不复述任何数字。
 */
export const SETTINGS_KEYS = {
  // 品牌与注册
  brandName: 'brand_name',
  // IRIDIUM_V1 D5(要求⑤):品牌色覆写键(空串 = 未设置)
  brandColor: 'brand_color',
  // UNBIOCTIUM_V1 批5 U5-1(业主令⑦):模型数据同步器两轨自动同步四键(094 播种;
  // 间隔域 = GATEWAY_NUMERIC_BOUNDS 单源:价格 1..=168 小时 / 目录 1..=720 小时)
  priceAutoSyncEnabled: 'price_auto_sync_enabled',
  priceSyncIntervalHours: 'price_sync_interval_hours',
  catalogAutoSyncEnabled: 'catalog_auto_sync_enabled',
  catalogSyncIntervalHours: 'catalog_sync_interval_hours',
  registrationEnabled: 'registration_enabled',
  loginPasswordEnabled: 'login_password_enabled',
  // 业主令②:邮箱验证码登录(默认停用;独立于密码登录开关)
  emailOtpLoginEnabled: 'email_otp_login_enabled',
  oauthSignupEnabled: 'oauth_signup_enabled',
  // OBSIDIAN_V2 要求⑩:第三方账号解绑总闸(预置关闭,管理台可启停)
  oauthUnbindEnabled: 'oauth_unbind_enabled',
  // RUTHENIUM_V1 D11:邀请机制总闸(预置关闭;开闸后注册面呈现邀请码输入)
  inviteEnabled: 'invite_enabled',
  // INVITE_REQUIRED_V1:邀请码必填(预置关闭;开闸后无码注册即拒)
  inviteRequired: 'invite_required',
  // OPAL_V1 D4:公开门户首页总闸(063 播种 true;关 ⇒ `/` 守卫分流)
  landingEnabled: 'landing_enabled',
  emailEnabled: 'email_enabled',
  emailVerificationEnabled: 'email_verification_enabled',
  // API 面
  apiKeyPrefix: 'api_key_prefix',
  maxApiKeysPerUser: 'max_api_keys_per_user',
  authRateLimitRpm: 'auth_rate_limit_rpm',
  // SILICON_V1 D7/V272:零隐性功能 —— 旧形态只在 bounds 露脸的两键 + 裸常量升格的第三键
  loginThrottleMaxFails: 'login_throttle_max_fails',
  loginThrottleMaxDelaySecs: 'login_throttle_max_delay_secs',
  loginThrottleBaseDelaySecs: 'login_throttle_base_delay_secs',
  // 推理面
  protocolConversionEnabled: 'protocol_conversion_enabled',
  // WO-141 令⑤:响应压缩开关(gzip/brotli;默认启用)
  responseCompressionEnabled: 'response_compression_enabled',
  // UNBITRIUM_V1 D4(业主令⑦⑩):重撮合次数上限 + 空回复重撮合开关
  rematchMaxAttempts: 'rematch_max_attempts',
  rematchOnEmpty: 'rematch_on_empty',
  // CADMIUM_V1 R8:上游身份回显开关(X-Upstream-Model)
  exposeUpstreamModel: 'expose_upstream_model',
  // ZIRCONIUM_V1 D1 / MOLYBDENUM_V1 D18:公开用量分析面总闸(/v1/analytics/*)
  usageAnalyticsPublic: 'usage_analytics_public',
  // OPAL_V1 D6/D7:公网开放面两总闸(063 播种 false 出厂关;开 ⇒ 匿名可达面)
  ecosystemPublic: 'ecosystem_public',
  rankingsPublic: 'rankings_public',
  // STRONTIUM_V1 D6:模型列表免鉴权总闸(071 播种 false)
  modelsPublic: 'models_public',
  // STRONTIUM_V1 D14:网站图标 URL(空串 = 项目出厂图标)
  siteAvatarUrl: 'site_avatar_url',
  // MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明(146 播种空串)
  redeemCodeUrl: 'redeem_code_url',
  redeemCodeNote: 'redeem_code_note',
  // 令①(第一百一十九次):社群群组列表(JSON 数组;`[]` = 未配置)
  communityGroups: 'community_groups',
  // OPAL_V1 D7:排行榜匿名 per-IP 节流(064 播种 30;0 = 不限)
  bodyLimitMbGateway: 'body_limit_mb_gateway',
  bodyLimitMbApi: 'body_limit_mb_api',
  batchLimit: 'batch_limit',
  pageSizeMax: 'page_size_max',
  groupSummaryLimit: 'group_summary_limit',
  byModelLimit: 'by_model_limit',
  usageMaxRangeDays: 'usage_max_range_days',
  // HYDRARGYUM_V1 D4(第七十次业主令① / 审计 L-12/L-16):读侧容量硬顶三键。
  // 此前是纯代码常量(analytics 172800s / catalog 7d / ingress 10 线)= 无配置通道;
  // 现与同族容量键一屏可管,出厂值逐字不变。
  analyticsHourMaxWindowSecs: 'analytics_hour_max_window_secs',
  // UNTRITRIUM 批4(令⑫a / Q5 单键):目录指标窗小时化,接替 catalog_window_days
  catalogWindowHours: 'catalog_window_hours',
  ingressLinesMax: 'ingress_lines_max',
  // IODINE_V1 D1/D7（第八十三次业主令①⑤）：Uptime 窗口 + 每用户上游连接上限
  uptimeWindowDays: 'uptime_window_days',
  upstreamRequestTimeoutSecs: 'upstream_request_timeout_secs',
  upstreamListTimeoutSecs: 'upstream_list_timeout_secs',
  streamIdleTimeoutSecs: 'stream_idle_timeout_secs',
  upstreamConnectTimeoutSecs: 'upstream_connect_timeout_secs',
  legCooldownSecs: 'leg_cooldown_secs',
  // YTTRIUM_V1 D1.1(V233):单渠道尝试序列上限(SILICON D7 补前端控件)
  upstreamAttemptCap: 'upstream_attempt_cap',
  // PRASEODYMIUM_V1 D3(ADR-P2):弹性参数键组(缺省 = 现状等值)
  resilienceBackoffMultiplierPermille: 'resilience_backoff_multiplier_permille',
  resilienceBackoffCapSecs: 'resilience_backoff_cap_secs',
  resilienceMaxCooldowns: 'resilience_max_cooldowns',
  resilienceFailureThreshold: 'resilience_failure_threshold',
  resilienceHalfOpenProbes: 'resilience_half_open_probes',
  // FERRUM_V1(INV-2 补面):错误率熔断三键(此前后端可配、管理面无入口)
  resilienceErrorRateWindowSecs: 'resilience_error_rate_window_secs',
  resilienceErrorRateMinSamples: 'resilience_error_rate_min_samples',
  resilienceErrorRateThresholdPermille: 'resilience_error_rate_threshold_permille',
  // PRASEODYMIUM_V1 D4(ADR-P5):重试预算栈
  retrySameLegMax: 'retry_same_leg_max',
  retryTotalTimeBudgetMs: 'retry_total_time_budget_ms',
  capacityQueueWaitMs: 'capacity_queue_wait_ms',
  capacityQueueMaxWaiters: 'capacity_queue_max_waiters',
  capacityBusyTtlSecs: 'capacity_busy_ttl_secs',
  // PRASEODYMIUM_V1 D6(ADR-P3):归因规则表启用位
  attributionRulesEnabled: 'attribution_rules_enabled',
  // UNQUADPENTIUM_V1 令⑤:估算用量计费开关
  billingBillEstimatedUsage: 'billing_bill_estimated_usage',
  // PRASEODYMIUM_V1 D7(ADR-P6):决策链采样率(千分)
  decisionSampleRatePermille: 'decision_sample_rate_permille',
  trustedProxyCidrs: 'trusted_proxy_cidrs',
  // 支付域(BISMUTH_V1 / TELLUR_V1)
  // URANIUM_V1 D3(业主第九十一次令⑤):充/提入口启停
  topupEnabled: 'topup_enabled',
  withdrawEnabled: 'withdraw_enabled',
  // UNTRIHEXIUM_V1 令⑪(2026-11-19):调用资金冻结启停 + TTL
  walletHoldEnabled: 'wallet_hold_enabled',
  walletHoldTtlSecs: 'wallet_hold_ttl_secs',
  paymentOrderTtlSecs: 'payment_order_ttl_secs',
  paymentMaxPendingOrders: 'payment_max_pending_orders',
  paymentCreateRpm: 'payment_create_rpm',
  paymentNotifyRpm: 'payment_notify_rpm',
  paymentDailyLimitUsd: 'payment_daily_limit_usd',
  paymentTopupMinUsd: 'payment_topup_min_usd',
  paymentTopupMaxUsd: 'payment_topup_max_usd',
  paymentRequestTimeoutSecs: 'payment_request_timeout_secs',
  paymentCnyPerUsdMicros: 'payment_cny_per_usd_micros',
  // 身份与安全
  jwtAccessTtlSecs: 'jwt_access_ttl_secs',
  jwtRefreshTtlSecs: 'jwt_refresh_ttl_secs',
  usernameMinLength: 'username_min_length',
  usernameMaxLength: 'username_max_length',
  usernameCharset: 'username_charset',
  passwordMinLength: 'password_min_length',
  passwordMaxLength: 'password_max_length',
  passwordRequireUpper: 'password_require_upper',
  passwordRequireLower: 'password_require_lower',
  passwordRequireDigit: 'password_require_digit',
  passwordRequireSymbol: 'password_require_symbol',
  verificationCodeLength: 'verification_code_length',
  verificationCodeTtlSecs: 'verification_code_ttl_secs',
  verificationResendIntervalSecs: 'verification_resend_interval_secs',
  verificationDailyLimit: 'verification_daily_limit',
  verificationMaxAttempts: 'verification_max_attempts',
  oauthStateTtlSecs: 'oauth_state_ttl_secs',
  // 邮箱准入
  emailDomainPolicy: 'email_domain_policy',
  emailDomainWhitelist: 'email_domain_whitelist',
  emailDomainBlacklist: 'email_domain_blacklist',
  emailBlockDisposable: 'email_block_disposable',
  emailRejectAliases: 'email_reject_aliases',
} as const

export type SettingsKey = (typeof SETTINGS_KEYS)[keyof typeof SETTINGS_KEYS]

/** 服务端登记了合法域的数值键(`bounds` 快照键集;序 = Rust 登记序无关)。 */
export const SETTINGS_NUMERIC_KEYS = [
  SETTINGS_KEYS.maxApiKeysPerUser,
  SETTINGS_KEYS.authRateLimitRpm,
  SETTINGS_KEYS.bodyLimitMbGateway,
  SETTINGS_KEYS.bodyLimitMbApi,
  SETTINGS_KEYS.batchLimit,
  SETTINGS_KEYS.pageSizeMax,
  SETTINGS_KEYS.groupSummaryLimit,
  SETTINGS_KEYS.byModelLimit,
  SETTINGS_KEYS.usageMaxRangeDays,
  // HYDRARGYUM_V1 D4(令①):读侧容量硬顶三键(界 = GATEWAY_NUMERIC_BOUNDS 单源)
  SETTINGS_KEYS.analyticsHourMaxWindowSecs,
  SETTINGS_KEYS.catalogWindowHours,
  SETTINGS_KEYS.ingressLinesMax,
  // IODINE_V1 D1/D7：两枚新键（界 = GATEWAY_NUMERIC_BOUNDS 单源）
  SETTINGS_KEYS.uptimeWindowDays,
  SETTINGS_KEYS.upstreamRequestTimeoutSecs,
  SETTINGS_KEYS.upstreamListTimeoutSecs,
  SETTINGS_KEYS.streamIdleTimeoutSecs,
  SETTINGS_KEYS.upstreamConnectTimeoutSecs,
  SETTINGS_KEYS.legCooldownSecs,
  SETTINGS_KEYS.upstreamAttemptCap,
  // UNBITRIUM_V1 D4(业主令⑦):重撮合次数上限(界 = GATEWAY_NUMERIC_BOUNDS 单源)
  SETTINGS_KEYS.rematchMaxAttempts,
  // PRASEODYMIUM_V1:弹性参数 / 预算 / 采样率(界 = GATEWAY_NUMERIC_BOUNDS 单源)
  SETTINGS_KEYS.resilienceBackoffMultiplierPermille,
  SETTINGS_KEYS.resilienceBackoffCapSecs,
  SETTINGS_KEYS.resilienceMaxCooldowns,
  SETTINGS_KEYS.resilienceFailureThreshold,
  SETTINGS_KEYS.resilienceHalfOpenProbes,
  // FERRUM_V1(INV-2 补面):错误率熔断三键(界 = GATEWAY_NUMERIC_BOUNDS 单源)
  SETTINGS_KEYS.resilienceErrorRateWindowSecs,
  SETTINGS_KEYS.resilienceErrorRateMinSamples,
  SETTINGS_KEYS.resilienceErrorRateThresholdPermille,
  SETTINGS_KEYS.retrySameLegMax,
  SETTINGS_KEYS.retryTotalTimeBudgetMs,
  SETTINGS_KEYS.capacityQueueWaitMs,
  SETTINGS_KEYS.capacityQueueMaxWaiters,
  SETTINGS_KEYS.capacityBusyTtlSecs,
  // UNBIOCTIUM_V1 批5 U5-1(业主令⑦):两轨自动同步间隔(界 = GATEWAY_NUMERIC_BOUNDS 单源)
  SETTINGS_KEYS.priceSyncIntervalHours,
  SETTINGS_KEYS.catalogSyncIntervalHours,
  SETTINGS_KEYS.attributionRulesEnabled,
  SETTINGS_KEYS.decisionSampleRatePermille,
  SETTINGS_KEYS.loginThrottleMaxFails,
  SETTINGS_KEYS.loginThrottleMaxDelaySecs,
  SETTINGS_KEYS.loginThrottleBaseDelaySecs,
  SETTINGS_KEYS.jwtAccessTtlSecs,
  SETTINGS_KEYS.jwtRefreshTtlSecs,
  SETTINGS_KEYS.usernameMinLength,
  SETTINGS_KEYS.usernameMaxLength,
  SETTINGS_KEYS.passwordMinLength,
  SETTINGS_KEYS.passwordMaxLength,
  SETTINGS_KEYS.verificationCodeLength,
  SETTINGS_KEYS.verificationCodeTtlSecs,
  SETTINGS_KEYS.verificationResendIntervalSecs,
  SETTINGS_KEYS.verificationDailyLimit,
  SETTINGS_KEYS.verificationMaxAttempts,
  SETTINGS_KEYS.oauthStateTtlSecs,
  // UNTRIHEXIUM_V1 令⑪:冻结 TTL(域 60..=86400,服务端 bounds 快照同尺)
  SETTINGS_KEYS.walletHoldTtlSecs,
  SETTINGS_KEYS.paymentOrderTtlSecs,
  SETTINGS_KEYS.paymentMaxPendingOrders,
  SETTINGS_KEYS.paymentCreateRpm,
  SETTINGS_KEYS.paymentNotifyRpm,
  SETTINGS_KEYS.paymentDailyLimitUsd,
  SETTINGS_KEYS.paymentTopupMinUsd,
  SETTINGS_KEYS.paymentTopupMaxUsd,
  SETTINGS_KEYS.paymentRequestTimeoutSecs,
  SETTINGS_KEYS.paymentCnyPerUsdMicros,
] as const

export type SettingsNumericKey = (typeof SETTINGS_NUMERIC_KEYS)[number]

/** `GET /admin/settings` bounds 快照条目(Rust `NumericBound` 的线上形状)。 */
export interface SettingBound {
  min: number
  max: number
  default: number
}
