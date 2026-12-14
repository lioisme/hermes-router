/**
 * STACK_V1 SD-01:`settingsApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import type { FooterLinkGroupDto } from '../types'
import { endpoints } from '../endpoints'
import { invalidateServerState, PUBLIC_CONFIG_QUERY_KEY } from '@/lib/query'
import type { SystemSettings, ErrorMessages, SettingsEnvelope, SettingsUpdateDto } from '../types'

export const settingsApi = {
  /** 系统设置读取(PORTAL_V1 §6.4;布尔面由契约测试保证线上即布尔,TY-04) */
  async settings(signal?: AbortSignal): Promise<SystemSettings> {
    const { data } = await http.get<SettingsEnvelope>(endpoints.adminSettings, { signal })
    return data.settings
  },
  /** 系统设置修改(全字段可选 PATCH;改后立即生效;PORTAL_V3 D10 增 api_key_prefix) */
  async updateSettings(patch: {
    max_api_keys_per_user?: number
    registration_enabled?: boolean
    login_password_enabled?: boolean
    // HARMONY_V1 D8:OAuth 建号总闸(与站内注册门解耦)
    oauth_signup_enabled?: boolean
    email_enabled?: boolean
    email_verification_enabled?: boolean
    api_key_prefix?: string
    // CRAFT_V1 D11: 品牌名
    brand_name?: string
    // WO-162 令⑤:公共页脚四键(links = 组数组;服务端归一化/校验)
    footer_enabled?: boolean
    footer_tagline?: string
    footer_links?: FooterLinkGroupDto[]
    footer_legal?: string
    // IRIDIUM_V1 D5(要求⑤): 品牌色;空串 = 清除覆写回到 CSS 出厂色
    brand_color?: string
    // UNBIOCTIUM_V1 批5 U5-1(业主令⑦):模型数据同步器两轨自动同步四键
    price_auto_sync_enabled?: boolean
    price_sync_interval_hours?: number
    catalog_auto_sync_enabled?: boolean
    catalog_sync_interval_hours?: number
    // T7:归档阈值七键(域 = 服务端数值边界)
    archive_call_logs_rows?: number
    archive_wallet_tx_rows?: number
    archive_ledger_rows?: number
    archive_outbox_rows?: number
    archive_quota_usage_rows?: number
    archive_low_water_pct?: number
    archive_batch_rows?: number
    // CALIBER_V1 D7: 协议转换开关(默认停用)
    protocol_conversion_enabled?: boolean
    // WO-141 令⑤:响应压缩开关(gzip/brotli;默认启用)
    response_compression_enabled?: boolean
    // SAMARIUM_V1 D6:逐协议启停(wire 名 → bool;未注册名服务端忽略)
    protocols?: Record<string, boolean>
    // CADMIUM_V1 R8:上游身份回显开关
    expose_upstream_model?: boolean
    // PRASEODYMIUM_V1 D3/D4/D6/D7/D12:弹性参数 / 预算 / 归因闸 / 采样率 / 总开关
    resilience_backoff_multiplier_permille?: number
    resilience_backoff_cap_secs?: number
    resilience_backoff_growth?: 'linear' | 'exponential'
    resilience_max_cooldowns?: number
    resilience_failure_threshold?: number
    resilience_half_open_probes?: number
    // FERRUM_V1(INV-2 补面):错误率熔断三键(PLATINUM_V2 D7/AC-10;域 = bounds 单源)
    resilience_error_rate_window_secs?: number
    resilience_error_rate_min_samples?: number
    resilience_error_rate_threshold_permille?: number
    retry_same_leg_max?: number
    retry_total_time_budget_ms?: number
    capacity_queue_wait_ms?: number
    capacity_queue_max_waiters?: number
    /** 容量失败后的本地短 TTL 繁忙标记(秒;0 = 关闭) */
    capacity_busy_ttl_secs?: number
    rematch_max_attempts?: number
    rematch_on_empty?: boolean
    attribution_rules_enabled?: number
    billing_bill_estimated_usage?: number
    decision_sample_rate_permille?: number
    // MOLYBDENUM_V1 D18:公开用量分析面总闸(AP12 四端对等的 PUT 腿)
    usage_analytics_public?: boolean
    // OPAL_V1 D6/D7:公网开放面两总闸(063 播种 false;开 ⇒ 匿名可达面)
    ecosystem_public?: boolean
    rankings_public?: boolean
    // STRONTIUM_V1 D6:模型列表免鉴权总闸(071 播种 false)
    models_public?: boolean
    // STRONTIUM_V1 D14:网站图标 URL(空串 = 项目出厂图标)
    site_avatar_url?: string
    // MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明(URL 空串 = 清除隐藏)
    redeem_code_url?: string
    /** 令①(第一百一十九次):社群群组列表(`[]` = 清空 ⇒ 顶栏无群组菜单) */
    community_groups?: Array<{ kind: 'qq' | 'telegram' | 'other', name: string, url: string }>
    redeem_code_note?: string
    // OPAL_V1 D7:排行榜匿名 per-IP 节流(0 = 不限;064 播种 30;界 = bounds)
    // SUMMIT_V1 D1:速率域两键退役(限额唯一事实源 = 订阅计划)
    // HARMONY_V1 D9: auth 面 per-IP 节流(0 = 不限)
    auth_rate_limit_rpm?: number
    // APOGEE_V1 D4.3: JWT 会话 TTL(逐请求读;改后新签发即生效;越界 400 invalid_jwt_ttl)
    jwt_access_ttl_secs?: number
    jwt_refresh_ttl_secs?: number
    // GRANITE_V1 D12: 身份策略
    username_min_length?: number
    username_max_length?: number
    username_charset?: 'alnum' | 'alnum_underscore' | 'free'
    password_min_length?: number
    password_max_length?: number
    password_require_upper?: boolean
    password_require_lower?: boolean
    password_require_digit?: boolean
    password_require_symbol?: boolean
    // MERIDIAN_V1 D8: 邮箱准入
    email_domain_policy?: 'off' | 'whitelist' | 'blacklist'
    email_domain_whitelist?: string
    email_domain_blacklist?: string
    email_block_disposable?: boolean
    email_reject_aliases?: boolean
    // ZENITH D15: 验证码策略(越界 400 invalid_verification_setting)
    verification_code_length?: number
    verification_code_ttl_secs?: number
    verification_resend_interval_secs?: number
    verification_daily_limit?: number
    verification_max_attempts?: number
    /** ORION_V1 D14:推理响应文案(PATCH;空串 = 恢复内置默认;越界 400 invalid_error_message) */
    error_messages?: Partial<ErrorMessages>
    // APOGEE_V1 D6.2:上游超时注入链(越界 400 invalid_timeout_setting;
    // connect 键为启动生效档 → 响应附 restart_required)
    upstream_request_timeout_secs?: number
    upstream_list_timeout_secs?: number
    stream_idle_timeout_secs?: number
    upstream_connect_timeout_secs?: number
    // CADMIUM_V1 R5:候选腿冷却寿命(秒;0 = 关闭本机制 = 回滚位;越界 400 invalid_rate_limit)
    leg_cooldown_secs?: number
    // YTTRIUM_V1 D1.1:单渠道尝试序列上限(1..=32;越界 400 invalid_rate_limit)
    upstream_attempt_cap?: number
    // SILICON_V1 D7/V272:账户级登录防爆破三键(0 = 关闭该闸;越界 400 invalid_rate_limit)
    login_throttle_max_fails?: number
    login_throttle_max_delay_secs?: number
    login_throttle_base_delay_secs?: number
    // APOGEE_V1 D6.1:容量 / 查询 / 计划域键(越界 400 invalid_setting_range;
    // body_limit_mb_* 为启动生效档 → 响应附 restart_required)
    body_limit_mb_gateway?: number
    body_limit_mb_api?: number
    batch_limit?: number
    page_size_max?: number
    group_summary_limit?: number
    by_model_limit?: number
    usage_max_range_days?: number
    // HYDRARGYUM_V1 D4(令① / L-12/L-16):读侧容量硬顶三键(越界 400 invalid_setting_range)
    analytics_hour_max_window_secs?: number
    // UNTRITRIUM 批4(令⑫a):目录指标窗(小时),接替 catalog_window_days
    catalog_window_hours?: number
    ingress_lines_max?: number
    // IODINE_V1 D1：Uptime 窗口
    uptime_window_days?: number
    // APOGEE_V1 D6.3-G4:OAuth state TTL(消孤儿:补写面)
    oauth_state_ttl_secs?: number
    // APOGEE_V1 D5:受信代理 CIDR(写后热重建;非法条目 400 invalid_trusted_proxy_cidr)
    trusted_proxy_cidrs?: string
    // APOGEE_V1 D6.3-G5:兑换码节流(0 = 不限;越界 400 invalid_rate_limit)
    // BISMUTH_V1 / TELLUR_V1:支付域(总闸 + 节流 + 单 TTL + 充值界 + 出站超时 +
    // 人民币折算率;越界 400 invalid_setting_range)
    // UNTRIHEXIUM_V1 令⑪:调用资金冻结启停 + TTL(越界 400 invalid_rate_limit)
    wallet_hold_enabled?: boolean
    wallet_hold_ttl_secs?: number
    payment_order_ttl_secs?: number
    payment_max_pending_orders?: number
    payment_create_rpm?: number
    payment_notify_rpm?: number
    payment_daily_limit_usd?: number
    payment_topup_min_usd?: number
    payment_topup_max_usd?: number
    payment_request_timeout_secs?: number
    payment_cny_per_usd_micros?: number
  }): Promise<SystemSettings> {
    // APOGEE_V1 D6.1:PUT 响应附 `restart_required`(写中启动生效档键时),
    // 位于信封顶层而非 settings 内 —— 显式并回,供设置页横幅提示
    const { data } = await http.patch<SettingsUpdateDto>(endpoints.adminSettings, patch)
    // STACK_V1 ST-04:设置面是 `/api/v1/public/config` 的主要来源(品牌名/色、注册与登录开关、
    // 验证码策略…)。失效在此**内建**,页面侧无从「忘记刷新」——旧形态 12 处手工接线
    // 是「改了就全绿、快照却恒陈旧」的成因(订阅者见 stores/ui.ts)。
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
    return data.restart_required === true
      ? { ...data.settings, restart_required: true }
      : data.settings
  },
}
