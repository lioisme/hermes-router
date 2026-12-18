/** 与后端 serde 结构逐一对应的领域类型（见 历史任务书 §2.1） */

import type { SettingBound, SettingsNumericKey } from './endpoints/settings'
import type { ErrorSource, PayerKind, ProtocolName, SettlementStatus } from '@/lib/domain/callFacts'

export interface UserPublic {
  /** RECTIFY_V3 P6:UUIDv7 文本 */
  id: string
  username: string
  /** ATLAS_V1 D4:null = 未绑定邮箱 */
  email: string | null
  is_admin: boolean
  /** PORTAL_V2 §5.5:启停位(0 = 停用:全局拒绝 + 强制登出) */
  is_active: boolean
  /** ATLAS_V1 D5:邮箱验证位(无邮箱用户语义上视为不适用,展示层按 email 判定) */
  email_verified: boolean
  /** ORBIT_V1 D4:初始管理员(部署锚点,管理面防护矩阵依据) */
  is_initial_admin: boolean
  /** COBALT_V1 D14(V355):测试人员(可调用测试档平台模型) */
  is_tester: boolean
  created_at: string
  /** HARMONY_V1 D9:最近一次成功登录快照(GRANITE_V1 D11 入库,本期兑现回传) */
  last_login_at: string | null
  last_login_ip: string
}

/** NOVA_V1 D3:登录/安全事件(account 1004 `auth_events`;七值事件闭集) */
export interface AuthEventDto {
  id: number
  event: 'register' | 'login' | 'login_failed' | 'oauth_login'
    | 'password_changed' | 'email_changed' | 'username_changed'
  ip: string
  user_agent: string
  detail: string
  created_at: string
}

/** NOVA_V1 D3:单用户详情快照(GET /admin/users/{id};用户信息页管理员视图)。
 *  APEX_V1 D2(要求②):聚合扩列 = 密码位 / 注册 IP / 第三方绑定 / 密钥数 /
 *  订阅 cycle+price(NOVA 契约欠账清算,与 /auth/me 同源) */
export interface AdminUserDetail {
  user: UserPublic
  token_version: number
  /** APEX D2:false = 无密码(OAuth-only 账号;空串哨兵派生) */
  password_set: boolean
  /** APEX D2:注册事件 IP(前代无事件账号 = null) */
  register_ip: string | null
  /** APEX D2:已绑定的第三方平台身份 */
  oauth_identities: OAuthIdentityDto[]
  /** APEX D2:本人 API 密钥数 */
  key_count: number
  /** 钱包余额(USD 十进制;micros_to_usd 单源口径) */
  wallet: { balance: number }
}

export interface TokenPair {
  access_token: string
  refresh_token: string
  token_type: 'bearer'
  expires_in: number
}

export interface MeResponse {
  user: UserPublic
  /** APEX_V1 D2(拍板 P9):本人会话版本真实值(信息页去 -1 哨兵) */
  token_version?: number
  /** AURUM_V1 D3:钱包余额(USD 十进制) */
  balance: number
  /** AURUM_V1 D8:false = 无密码(OAuth-only 账号;首次设密免验当前密码) */
  password_set?: boolean
  /** RHODIUM_V1 D9(要求⑨):注册时 IP(与管理员面同字段;资料页指标集恒在) */
  register_ip?: string | null
}

/** RHODIUM_V1 D9(要求⑨):安全事件分页信封 —— admin 面与本人面同一形状
 *  (两轨各写一份内联字面量即双事实源,现收于此)。 */
export interface AuthEventsPage {
  events: AuthEventDto[]
  total: number
  page: number
  page_size: number
}

/** 2026-12-13 业主令⑨:逐会话实体(UA/IP/时间/当前标记)。 */
export interface SessionDto {
  id: string
  user_agent: string
  ip: string
  created_at: number
  last_seen_at: number
  expires_at: number
  revoked_at: number | null
  revoked_reason: string
  current: boolean
  active: boolean
}
export interface SessionListDto {
  object: 'list'
  data: SessionDto[]
  total: number
}
export interface SessionBatchResult {
  results: Array<{ id: string, ok: boolean }>
  succeeded: number
  failed: number
}

/**
 * STACK_V1 TY-02:管理端事件行的**归因增量**(本人面按定义不含这两枚)。
 * 曾是一份内联字面量写在调用点,现与本人面共享 `AuthEventDto` 作基座。
 */
export interface AdminAuthEventRow extends AuthEventDto {
  user_id: string | null
  username: string
}
export interface AdminAuthEventsPage {
  events: AdminAuthEventRow[]
  total: number
  page: number
  page_size: number
}

/** AURUM_V1 D8:/auth/oauth/identities 行;FORGE_V1 D9 增 provider 侧档案 */
export interface OAuthIdentityDto {
  provider: string
  /** STRONTIUM_V1 D9:provider 侧用户 ID(不只用户名;内置驱动为数字 id 形态,custom 经 id_path 声明位提取) */
  provider_account_id: string
  provider_username: string
  created_at: string
  /** FORGE_V1 D9:provider 侧账号邮箱(primary+verified;null = 未取得) */
  provider_email: string | null
  /** provider 账号注册时间(epoch 秒;账号年龄策略事实源;null = 未取得) */
  provider_created_at: number | null
  /** 最近档案同步时刻(epoch 秒;手动刷新 60s 节流判据;null = 未刷新) */
  synced_at: number | null
}

/** HORIZON_V1 D5:身份策略匿名面(注册/改名/改密表单的 zod 边界单源;GRANITE D12 键族) */
export interface PublicValidationDto {
  username_min: number
  username_max: number
  username_charset: UsernameCharsetKind
  password_min: number
  password_max: number
  password_require_upper: boolean
  password_require_lower: boolean
  password_require_digit: boolean
  password_require_symbol: boolean
}

export type UsernameCharsetKind = 'alnum' | 'alnum_underscore' | 'free'

/** GET /public/config(AURUM_V1 D8;HARMONY_V1 D7:oauth.providers 数组化退役具名布尔) */
export interface PublicConfigDto {
  brand_name: string
  /**
   * CALIFORNIUM_V1 D1(CF-02)→ EINSTEINIUM_V1 D1(EI-05):部署角色匿名面
   * (env 事实,非设置键)。`standalone`(缺省/缺字段)| `staging`(持久化测试环境,
   * 独立库、发版默认保留)| `test-replica`(历史角色,仅解析兼容)。
   * 消费面 = 管理台常驻徽章的显隐与文案单源。
   */
  deployment_role?: string
  /**
   * IRIDIUM_V1 D5(业主要求⑤「管理员可以自定义品牌色」):品牌色覆写值,形状 `#RRGGBB`;
   * 空串 = 未设置(用 `assets/index.css` 出厂实测色)。暗档提亮与压底文字配对
   * 由 `lib/color.ts` 从此值派生 ⇒ 管理员只需填一枚色。缺字段 = 未升级后端。
   */
  brand_color?: string
  registration_enabled: boolean
  login_password_enabled: boolean
  /** 业主令②:邮箱验证码登录(缺字段 = 未升级后端/停用 ⇒ 不呈现)。 */
  email_otp_login_enabled?: boolean
  email_enabled: boolean
  /** APEX_V1 D7(要求⑦):providers 升格声明元数据对象数组(display_name/icon_key 单源) */
  oauth: { providers: OAuthProviderInfo[] }
  /** URANIUM_V1 D3(业主第九十一次令⑤):充/提入口启停(缺字段 = 未升级后端,放行) */
  topup_enabled: boolean
  withdraw_enabled: boolean
  /** ZENITH_V1 D5:验证码策略匿名面(OTP 槽位/倒计时/提示文案参数化) */
  verification?: {
    code_length: number
    ttl_secs: number
    resend_interval_secs: number
    daily_limit: number
  }
  /** HORIZON_V1 D5(REQ-03/NM-36):身份策略边界匿名面 —— 缺字段 = 未升级后端,
   *  前端回落 `lib/policy.ts` 的编译期缺省(与 Rust `*_POLICY_DEFAULT` 同值) */
  /** IODINE_V1 D1（令①）：Uptime Bars 日桶窗口（缺字段 = 未升级后端 ⇒ 30）。 */
  uptime_window_days?: number
  validation?: PublicValidationDto
  /**
   * LUMEN_V1 D4(业主要求③):网关推理入口面自证清单(与路由装配同吃后端
   * `INGRESS_LEGS`)。`protocol` = 协议 wire 标识,null = 非 canonical 方言腿
   * (图片透传)。**Base URL 不在此列** —— 调用 origin 由客户端决定,
   * 呈现一律 `${location.origin}${path}`。缺字段 = 未升级后端 ⇒ 卡整块缺位。
   */
  ingress?: IngressLegDto[]
  /**
   * STRATUM_V1 D8(业主要求⑦):运维登记的**对外线路**(origin 清单,可为空)。
   * 与 `ingress`(协议方言腿)正交:腿 = 路径,线路 = 入口域名。
   * 当前页 origin 恒由客户端自算,不在本清单内。缺字段 = 未升级后端 ⇒ 线路区缺位。
   */
  /** ZIRCONIUM_V1 D9(业主令①):行对象化 = origin + 展示名(多线可辨;A-12 销项) */
  ingress_lines?: PublicIngressLine[]
  /** RUTHENIUM_V1 D11:邀请机制总闸(注册页邀请码输入显隐) */
  invite_enabled?: boolean
  /** INVITE_REQUIRED_V1:邀请码必填(注册面强制) */
  invite_required?: boolean
  /** OPAL_V1 D4:公开门户首页总闸(063 播种 true;关 ⇒ `/` 守卫按会话态分流) */
  landing_enabled?: boolean
  /** OPAL_V1 D7:生态图鉴公网开放总闸(063 播种 false;开 ⇒ `/ecosystem` 匿名可达) */
  ecosystem_public?: boolean
  /** OPAL_V1 D7:排行榜公网开放总闸(063 播种 false;开 ⇒ 匿名面按两级 AND 放行) */
  rankings_public?: boolean
  /** STRONTIUM_V1 D6:模型列表免鉴权总闸(071 播种 false;开 ⇒ /v1/models 匿名可达) */
  models_public?: boolean
  /** WO-164 令⑦:法务页启用闸(缺字段 = 未升级后端 ⇒ 停用) */
  legal_privacy_enabled?: boolean
  legal_terms_enabled?: boolean
  /** STRONTIUM_V1 D14:网站图标 URL(空串 = 项目出厂图标) */
  site_avatar_url?: string
  /** MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明(空串 = 未配置 = 钱包零新增元素) */
  redeem_code_url?: string
  redeem_code_note?: string
  /** 令①(第一百一十九次):社群群组(空数组/缺字段 = 顶栏无群组菜单) */
  community_groups?: CommunityGroupDto[]
  /** WO-162 令⑤:公共页脚(缺字段 = 未升级后端 ⇒ 不渲染;匿名面可配) */
  footer?: PublicFooterDto
}

/** WO-162 令⑤:页脚链接组(标题 1..=40 字符;链接 0..=8;url = http(s) 或站内 `/…`) */
export interface FooterLinkDto {
  label: string
  url: string
}

export interface FooterLinkGroupDto {
  title: string
  links: FooterLinkDto[]
}

export interface PublicFooterDto {
  enabled: boolean
  tagline: string
  links: FooterLinkGroupDto[]
  legal: string
}

/** 令①:社群群组条目(`kind` 闭集 = QQ / Telegram / 其他;`url` 恒 http(s)) */
export interface CommunityGroupDto {
  kind: 'qq' | 'telegram' | 'other'
  name: string
  url: string
}

/** STRONTIUM_V1 D10:客户端白名单批量操作出参(部分成功契约;affected = 实际命中行数) */
export interface ClientWhitelistBatchOpDto {
  items: { id: string, ok: boolean, error?: string }[]
  affected: number
}

/** LUMEN_V1 D4:一条可调用入口腿 */
export interface IngressLegDto {
  protocol: string | null
  path: string
  /** 该方言可跑的最小请求体(与端点同处服务端登记 ⇒ 前端零方言感知) */
  sample: string
}

/** AURUM_V1 D3:钱包流水行(amount 带符号 USD,负 = 支出)。
 * `kind` 闭集 = 迁移 2076 重建后的 CHECK(`subscription` 随订阅域物理退役;FERRUM_V1 D5);
 * 三向对账(migration ⇄ 本联合 ⇄ 五语词典)由 `scripts/validation/enum_closure.mjs` 常驻守。 */
export interface WalletTransactionDto {
  id: number
  kind: 'topup' | 'adjust' | 'usage' | 'producer_income' | 'withdraw' | 'redeem'
  amount: number
  balance_after: number
  ref_id: string | null
  memo: string
  created_at: string
}

export interface WalletTransactionsPage {
  transactions: WalletTransactionDto[]
  total: number
  page: number
  page_size: number
}

/** ORBIT_V1 D3:邮件模板集条目 */
export interface MailTemplateSetDto {
  id: number
  name: string
  description: string
  /** GRANITE_V1 D7:单活 is_active 退役 → 场景绑定派生列 */
  bound_purposes: string[]
  /** 已落行的 (purpose, locale) 槽位数(共 6 槽) */
  slot_count: number
  created_at: string
  updated_at: string
  /** 仅单查(get)返回:槽位明文内容 */
  templates?: MailTemplateSlotDto[]
}

/** ORBIT_V1 D3:槽位(场景 × 语种;字段 null = 回落内置默认) */
export interface MailTemplateSlotDto {
  purpose: 'register' | 'rebind_email' | 'password_reset'
  locale: 'zh' | 'en'
  subject: string | null
  html: string | null
  txt: string | null
}

/** ORBIT_V1 D3:槽位整槽提交(字段 null = 清除回落内置) */
export interface MailTemplateSlotRequest {
  purpose: string
  locale: string
  subject: string | null
  html: string | null
  txt: string | null
}

/** ORBIT_V1 D3:预览渲染结果(覆盖 + 内置回退合并) */
export interface MailTemplatePreviewDto {
  subject: string
  html: string
  text: string
}

/** PORTAL_V3 D9:发件邮箱池条目(密码不出库) */
export interface MailSenderDto {
  id: number
  label: string
  host: string
  port: number
  username: string
  from_address: string
  tls: string
  is_enabled: boolean
  created_at: string
  updated_at: string
}

/** AURUM_V1 D6/D7:保留名群组(群组 = 管理维度;名单 = 强制维度平铺唯一) */
export interface ReservedGroupDto {
  id: number
  name: string
  is_builtin: boolean
  created_at: string
  names: ReservedNameEntryDto[]
}

export interface ReservedNameEntryDto {
  name: string
  group_id: number
  /** builtin = 目录成员(可经 restore 重现);custom = 管理员手工添加 */
  source: 'builtin' | 'custom'
  reason: string
  created_at: string
}

/** OPAL_V1 D11:客户端身份白名单条目(排行榜客户端维身份字典;UA 锚 = 带前缀模式) */
export interface ClientWhitelistItem {
  id: number
  /** 分类键(`call_logs.client_key` 落值;ASCII 小写 slug,UNIQUE NOCASE) */
  name: string
  /** 呈现名(排行榜客户端维行名直出;写后热重建即生效) */
  display_name: string
  /** UA 锚定模式:`contains:<needle>` / `prefix:<needle>`(needle 非空) */
  ua_pattern: string
  /** 分类先匹配序(数字小者先行;与接入点优先级语义同构) */
  priority: number
  is_active: boolean
  /** 行级展示色(null = 呈现层回落派生色;仅客户端维 rank 行投影) */
  color: string | null
  /** builtin = 内置种子成员(可经 restore 重现;管理同律可改可删) */
  builtin: boolean
  created_at: number
}

export type RoutingStrategy = 'priority_weight' | 'weighted_round_robin' | 'failover' | 'random'

export const ROUTING_STRATEGIES: RoutingStrategy[] = [
  'priority_weight',
  'weighted_round_robin',
  'failover',
  'random',
]

/** PRASEODYMIUM_V1(072):路由策略注册表行(路由层 kind 词表,ADR-P1) */
export type RoutePolicyKind =
  | 'priority_weight'
  | 'weighted_round_robin'
  | 'failover'
  | 'random'
  | 'least_inflight'
  | 'least_cost'

/** PRASEODYMIUM_V1(072):凭证调度策略 kind 词表(ADR-P1 同构) */
export type AttemptPolicyKind =
  | 'credential_major'
  | 'round_robin_endpoint_major'
  | 'weighted_random'
  | 'fill_first'

/** YTTRIUM_V1 D1.6 + PRASEODYMIUM_V1 D8:腿熔断快照行 */
export interface LegHealthEnvelope { object: string; legs: LegHealthRowDto[] }

export interface LegHealthRowDto {
  channel_id: number
  endpoint_id: number | null
  credential_id: number | null
  state: 'closed' | 'open' | 'half_open'
  streak: number
  until_epoch: number
}

/** PRASEODYMIUM_V1:策略行信封(TY-01 具名承载) */
export interface RoutingPolicyEnvelope { routing_policy: RoutingPolicyDto }

/** PRASEODYMIUM_V1:归因规则行信封(TY-01 具名承载) */
export interface ErrorRuleEnvelope { error_rule: ErrorRuleDto }

/** PRASEODYMIUM_V1:策略注册表列表信封 */
export interface RoutingPoliciesEnvelope { object: string; items: RoutingPolicyDto[] }

/** PRASEODYMIUM_V1:归因规则列表信封 */
export interface ErrorRulesEnvelope { object: string; items: ErrorRuleDto[] }

/** PRASEODYMIUM_V1:决策链列表信封 */
export interface RoutingDecisionsEnvelope { object: string; request_id?: string; items: RoutingDecisionDto[] }

/** PRASEODYMIUM_V1:挂靠/解绑响应(键名随资源;TY-01 承载) */
export interface PolicyBindingEnvelope { routing_policy_id: number | null; attempt_policy_id?: number | null }

/** PRASEODYMIUM_V1:账号窗解除响应 */
export interface AccountWindowResetEnvelope { reset: boolean }

/** HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):账号禁用窗一条生效行。
 * 事实源 = `upstream_account_blocks`(跨重启);`blocked_until = null` = 永久窗。 */
export interface AccountBlockDto {
  id: number
  channel_id: number
  account_key: string
  credential_id: number | null
  reason_code: string
  blocked_until: number | null
  created_at: number
}

/** HYDRARGYUM_V1 D5:列表响应 —— 两个视图**分开**:`blocks` = DB 生效行(跨重启);
 * `cooling` = **本实例** TTL 冷却窗(进程内瞬态,重启即清)。 */
export interface AccountBlocksEnvelope {
  blocks: AccountBlockDto[]
  cooling: { channel_id: number, account_key: string }[]
  cooling_scope: 'instance'
}

/** HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-009/V-010/V-015):错误契约登记簿一行。
 * `http_status = null` = 状态随上游应答动态决定(驱动侧 OAuth 面);
 * `http_status_alts` 非空 = 同码多状态(V-010 同族,不隐藏)。 */
export interface ErrorRegistryRow {
  code: string
  http_status: number | null
  http_status_alts: string | null
  allowed_sources: string
  message_template: string | null
  passthrough_upstream: number
  is_protection: number
  is_active: number
  derivation: string
  sites: number
}

export interface ErrorRegistryEnvelope {
  items: ErrorRegistryRow[]
  /** 主责域闭集单源(与写侧校验同源;前端零第二份名单) */
  sources: string[]
  total: number
}

/** PRASEODYMIUM_V1:重排响应 */
export interface ErrorRulesReorderEnvelope { reordered: number }

export interface RoutingPolicyDto {
  id: number
  name: string
  kind: string
  params: Record<string, unknown> | null
  is_active: boolean
  created_at: number
}

export interface ErrorRuleDto {
  id: number
  name: string
  priority: number
  match_status: number | null
  match_code: string | null
  match_keyword: string | null
  failure_class: string
  is_active: boolean
  hit_count: number
  created_at: number
  updated_at: number
  /** HYDRARGYUM_V1 D6d(令③ / 审计 V-009/V-015):三输出列(null = 沿用现行为 = 回滚位)。
   * `stable_code` 命中即把上游原码归一为该稳定码(必须是登记簿在册码);
   * `message_override` 覆盖客户端文案;`client_visible = false` ⇒ 客户端只出通用文案
   * 且不透传上游原文(管理端台账仍完整)。 */
  stable_code?: string | null
  message_override?: string | null
  client_visible?: boolean | null
}

export interface RoutingDecisionDto {
  id: number
  request_id: string
  virtual_model_id: number | null
  layer: string | null
  route_id: number | null
  channel_id: number | null
  endpoint_id: number | null
  credential_id: number | null
  action: string | null
  failure_class: string | null
  rule_id: number | null
  detail: string | null
  elapsed_ms: number | null
  created_at: number
}

/** FERRUM_V1 D3(ADR-FR-03/11;AC-10):厂商驱动 manifest 声明面(`VendorDto` /
 *  `VendorFormField` / `VendorI18nEntry` / `VendorConfig` / `VendorAccountKind` /
 *  `VendorUserAgentPolicy` / `VendorClientEnvelope` / `VendorsEnvelope`)随
 *  `/api/v1/admin/vendors` 与 vendors 表整链退役 —— 单驱动一元化后前端不再消费任何
 *  厂商声明面;连接直持协议集(`ChannelDto.protocols`)。 */

export interface ChannelDto {
  id: number
  /** MERIDIAN_V1 D2:连接唯一 ID(023 起 NOT NULL;展示命名空间,可改) */
  slug: string
  /** FERRUM_V1 D3(ADR-FR-03):出口协议集(连接直持;服务端 JSON 数组文本 → 数组;
   *  UNBIHEXIUM_V1 D5:闭集单源 = `lib/callFacts.ts`,⇄ `drivers_trait::Protocol`) */
  protocols: ProtocolName[]
  /** 渠道自定义 User-Agent(HARDEN_V1 T1.3);空串 = 网关默认 */
  user_agent: string
  /** RADON_V1 D10:所有者列随旧供给模式物理退役;所有权锚 = provider_instances */
  model_count: number
  is_active: boolean
  created_at: string
  updated_at: string
  /** RECTIFY_V1 §5.2:活跃接入点/凭据计数(列表响应带) */
  endpoint_count?: number
  credential_count?: number
  has_credential?: boolean
}

/** 接入点(RECTIFY_V1 §5.2,迁移 008):priority 数字小者先行 */
export interface ChannelEndpointDto {
  id: number
  channel_id: number
  base_url: string
  priority: number
  is_active: boolean
  /** CRAFT_V1 D2: 内置标记(manifest 模板种入,仅可启停) */
  built_in: boolean
  /** CRAFT_V1 D2: 协议作用域(manifest 声明;null = 不限) */
  protocols: ProtocolName[] | null
  created_at: string
  updated_at: string
}

/** 凭据(RECTIFY_V1 §5.2):仅掩码,明文走 reveal */
export interface ChannelCredentialDto {
  id: number
  channel_id: number
  label: string
  key_hint: string
  is_active: boolean
  created_at: string
  /** FOUNDRY_V1 D1:'apikey'(手填/存量)‖ 'oauth'(上游授权铸造) */
  kind?: 'apikey' | 'oauth'
  /** 铸造该凭据的上游提供方 id(非 OAuth 行缺省) */
  oauth_provider_id?: string
  /** access_token 到期(RFC3339;上游未声明过期则缺省) */
  expires_at?: string
}

/** GET /admin/channels/{id}:单查(内嵌双池明细;RECTIFY_V1 §6.1) */
export interface ChannelDetailDto extends ChannelDto {
  endpoints: ChannelEndpointDto[]
  credentials: ChannelCredentialDto[]
}

/** GET …/credentials/{cid}/reveal(管理员) */
export interface ChannelCredentialRevealDto {
  id: number
  channel_id: number
  key: string
}

/** SAMARIUM_V1 D7:标准化余额事实(驱动 query_balance 归一出口;金额 = 十进制串) */
/** SAMARIUM_V1 D8:支付驱动注册表条目(前端 kind 清单单源;新建通道下拉吃这里) */
export interface PaymentDriverDto {
  kind: string
  has_query: boolean
  requires_provider_trade_no: boolean
  server_side_create: boolean
}
export interface PaymentDriversEnvelope { object: string; payment_drivers: PaymentDriverDto[] }

/** UNTRIOCTIUM T12:管理面凭据余额信封(VS-34a:SDK 调用点禁内联响应形状)。 */
export interface AdminCredentialBalanceEnvelope { balance: ChannelBalanceDto }
export interface ChannelBalanceDto {
  currency: string
  balance: string
  total_used: string | null
  /** UNTRIOCTIUM T3(WO-136):总额度(进度条分母;上游未给 = 省略)。 */
  total?: string | null
  /** UNQUADNILIUM_V1 令②:领取额度能力位(驱动 supports_claim 单源)。 */
  claimable?: boolean
}
/** UNQUADNILIUM_V1 令②:领取额度结果(驱动 claim_quota 归一出口)。 */
export interface ClaimQuotaDto {
  claimed: boolean
  claimed_plan_ids: string[]
  already_claimed: boolean
  message: string
}
/** UNQUADNILIUM_V1 令④追补:领取人机验证风控配置(阿里云滑块 SDK 初始化要素)。 */
export interface ClaimCaptchaConfigDto {
  enabled: boolean
  prefix: string
  sceneId: string
  region: string
}
export interface ChannelCredentialBalanceEnvelope {
  object: string
  channel_id: number
  credential_id: number
  balance: ChannelBalanceDto
}


export type TestResult = { ok: boolean; model_count: number; models: string[] }

/** 目录条目(VERTEX_V1 D1,REQ-01/02):仅名称 + 上游成本参考价。
 *  模态 / context / max-out 元数据随网关能力感知退役(不变量 V9)。 */
export interface CatalogModelEntry {
  name: string
  price_input_per_1m_usd?: number
  price_output_per_1m_usd?: number
}

/** 上游模型只读目录(POLISH_V1 D1):一键发现的便捷预填数据源(VENDOR_V1 D6;
 *  SUMMIT_V1 D8:条目从纯字符串升级为结构化对象) */
export type ChannelCatalog = {
  channel_id: number
  vendor: string
  models: CatalogModelEntry[]
  total: number
}

/** 模态闭集与能力声明经 VERTEX_V1 D1 整体退役(网关不感知模型能力,V9)。 */

export interface PhysicalModelDto {
  /** DUBNIUM_V1 D4(令④):`id` = 专业 ID(`mdl_<uuidv7>`;旧自增 int 退役)。 */
  id: string
  channel_id: number
  /** PINNACLE_V1 D4(业主要求④):显示名列退役 —— 实体身份 = 上游 wire 锚 */
  vendor_model_id: string
  /** NOBELIUM_V1 D3:上游模型零参数 —— 三价参考列随迁移 131 退役
   *  (计价唯一住址 = 平台模型)。 */
  config: Record<string, unknown>
  // APEX_V1 D9/D10:source(「手动/同步」来源标签,027 退役)与 protocols
  // (逐模型协议徽标 = 渠道属性复读)两级前端概念退役 —— 协议是提供商级指标(①信息区)
  is_active: boolean
  // RUTHENIUM_V1 D3/V91:归属随行自带(服务端富化,列表与单实体写响应同形)——
  // 展示位禁再以截断分页字典反查渠道(CAESIUM D9 同类回潮的根治面)
  channel_slug: string
  channel_is_active: boolean
  /** THALLIUM_V1 D6.1(V248):归属渠道的厂商图标键随行自带(manifest 声明;
   *  null = 无声明);呈现律「厂商身份处必挂 DriverIcon」的行级数据源 */
  channel_vendor_icon: string | null
  /** XENON_V1 D10/V257:模型厂商归因随行自带(服务端 `shared::modelvendor` 闭集
   *  分类器单源派生;键 = lobe 池基名,可直接当图标键;哨兵 other/unknown) */
  model_vendor: string
  /** 权威展示名;哨兵键(other/unknown)恒空串 ⇒ 前端按 i18n 键投影 */
  model_vendor_name: string
  /** YTTRIUM_V1 D4.4(V241):`stats=1` 直出的近 30 天用量(列表 API 一次性
   *  完整数据;独立分组聚合在本页退役)。未带开关的调用面(Combobox 等)= 无键 */
  stats?: {
    calls: number
    total_tokens: number
    prompt_tokens: number
    completion_tokens: number
    cached_tokens: number
    /** 分母 0 = null(UNTRITRIUM 批4) */
    success_rate: number | null
  }
}

/**
 * 平台模型**基本线形**（= 后端 `public_virtual` 手写出口的键集；WO-154 令⑤ 起由
 * `dto_drift` 出口登记钉住）。派生列（策略 kind / 容量 / 腿数）只在相应端点追加，
 * 不属本接口 —— 编辑表单回填只准消费本线形 + 自身端点确实下发的键。
 */
export interface VirtualModelWire {
  id: number
  name: string
  description: string
  /** WO-141 令⑬:厂商归因(名称派生;vendor_registry 白名单单源) */
  vendor_key?: string
  vendor_display_name?: string
  /** WO-154 令⑤:策略挂靠(可空 = 缺省 priority_weight);旧 `routing_strategy` 列已退役 */
  routing_policy_id?: number | null
  /** 平台定价(CALIBER_V1:计费唯一来源,USD/1M 三价 input/output/cache) = **基准价** */
  input_price: number
  output_price: number
  cache_price: number
  cache_write_price?: number
  /**
   * LAWRENCIUM_V1 D5(令⑧):价格书 —— 收购/出售双倍率(1.0 = 1×)。
   * 有效售价 = 基准价 × sale_multiplier;有效收购价 = 基准价 × purchase_multiplier;
   * `purchase_multiplier ≤ sale_multiplier` 由服务端 DB CHECK + 写入口保证。
   */
  sale_multiplier: number
  purchase_multiplier: number
  sale_multiplier_ppm: number
  purchase_multiplier_ppm: number
  /** 有效售价(计算值;消费者目录同口径) */
  sale_input_price: number
  sale_output_price: number
  sale_cache_price: number
  sale_cache_write_price?: number
  sale_price_per_request: number
  /** 有效收购价(计算值;生产者条款/管理面) */
  purchase_input_price: number
  purchase_output_price: number
  purchase_cache_price: number
  purchase_cache_write_price?: number
  purchase_price_per_request: number
  /** PLATINUM_V2 D4:描述性元数据(目录/呈现;不参与请求准入) */
  context_window?: number | null
  max_output_tokens?: number | null
  /** WO-164 令④⑤:同步模态 + 自由标签 + 元数据锁。 */
  input_modalities?: string[]
  output_modalities?: string[]
  tags?: string[]
  metadata_sync_locked?: boolean
  metadata_synced_at?: number | null
  /** 15D D02:计价模式 —— per_token 按量(缺省)/ per_request 按次(应付恒为按次单价) */
  pricing_mode: PricingMode
  /** 15D D02:按次单价(USD/call;per_request 模式下的应付恒值,Token 仅观测) */
  price_per_request: number
  /**
   * COBALT_V1 D14(V355):档位 —— normal 普通 / test 测试(仅测试人员可调,名补 `:test`)
   * / free 免费(名补 `:free`)。ROENTGENIUM TG07:类型与价格解耦(指标禁改写价格);
   * 免费/测试最终价由售出倍率实现(缺省 0;free 档倍率仅 0),不通过改写价格。
   */
  model_tier: ModelTier
  /** COBALT_V1 D12(V352):价格同步锁(1 = 同步不覆写本行三价) */
  price_sync_locked: boolean
  // VERTEX_V1 D5(业主要求⑨):行级公开位退役 —— 目录访问收敛为全局单开关
  is_active: boolean
  created_at: string
}

export interface VirtualModelDto extends VirtualModelWire {
  /** 生效策略 kind(列表派生:策略行 kind,未挂靠 = priority_weight) */
  routing_policy_kind?: string | null
  /** Detail GET: aggregate live upstream capacity; 0 = unlimited (or no live candidates). */
  capacity_limit?: number
  /**
   * CADMIUM_V1 R9b(AC-17 运营面):此刻可服务腿数(R2 同源谓词)。
   * 仅列表面派生列(详情/写响应不带 ⇒ undefined);< 2 ⇒ 策略与权重是死配置。
   */
  routable_legs?: number
  /** GERMANIUM_V1 D6:登记腿总数(可用率分母;两数同表两聚合) */
  registered_legs?: number
}

/** COBALT_V1 D14(V355):平台模型三档闭集。 */
export type ModelTier = 'normal' | 'test' | 'free'

/** 15D D02:计价模式闭集(per_token 按量缺省 / per_request 按次)。 */
export type PricingMode = 'per_token' | 'per_request'

/** UNBIOCTIUM_V1 批5 U5-1(业主令⑦):模型数据同步器统一状态(GET /admin/model-sync/status)。
 *  两轨任务(目录 models.dev + 价格三源)+ 自动同步开关/间隔 + 价格覆盖态 + 近期运行史。 */
export interface ModelSyncStatusDto {
  price: {
    total: number
    synced: number
    locked: number
    /** 源清单携带金额口径元数据(unit = per_token | per_million) */
    sources: { id: string, url: string, unit: string }[]
  }
  catalog: {
    sources: CatalogSourceDto[]
  }
  auto_sync: {
    price_enabled: boolean
    price_interval_hours: number
    catalog_enabled: boolean
    catalog_interval_hours: number
  }
  recent_runs: {
    task: string
    started_at: number
    finished_at: number | null
    duration_ms: number | null
    fetched: number
    updated: number
    skipped_locked: number
    unmatched: number
    error: string | null
  }[]
}

/** TOPAZ_V1 D3 + **YTTERBIUM_V1 D5(业主令⑤)**:一次价格同步结果
 *  （POST /admin/model-sync/models_dev/run）。
 *  `unit` = 本次源的金额口径;`partial_source` = 源内部分价缺失条数;
 *  `partial_hit` = 命中的部分价条目数(只写了 input/cache,output 保留原值)。 */
export interface PriceSyncResultDto {
  price_source: string
  unit: string
  fetched: number
  updated: number
  skipped_locked: number
  unmatched: number
  partial_source: number
  partial_hit: number
}

/** 后端 route 行的 is_active 是 0/1 整数 → 归一为 boolean */
export interface RouteDtoRaw {
  id: number
  virtual_model_id: number
  /** DUBNIUM_V1 D4(令④):上游模型引用 = 专业 ID(`mdl_<uuidv7>`)。 */
  physical_model_id: string
  weight: number
  priority: number
  is_active: number | boolean
  /** ORION_V1 D5:上游模型归属(list 出参增量下发;PINNACLE D4 显示名桥接退役) */
  channel_id?: number
  vendor_model_id?: string
  channel_slug?: string
  /** CAESIUM_V1 D9:路由行身份与可用性**自带**(V52:行数据自证,禁经截断候选页反查) */
  physical_model_is_active?: boolean
  channel_is_active?: boolean
  /** 关联模型的服役状态(active/cooling/open/retired)。 */
  health?: EntityHealthDto
  /** 业主令 2026-12-11 第二批：进程内已知余量快照（--instance 维度）。 */
  capacity?: RouteCapacityDto
}

export interface RouteCapacityDto {
  available: boolean
  busy: boolean
  inflight: number
  limit: number
  instance_free: boolean
}
/**
 * CAESIUM_V1 D9:归属三列在类型上**必到**(`list_routes_with_target` 与
 * `get_route_with_target` 同形 INNER JOIN,`vendor_model_id`/`channel_slug`
 * 皆非空 String;写路径经 APEX D11「快照 ⊇ 列表行形」同源)。
 * 之所以收紧而非留 optional:行名的唯一合法来源就是这三列,optional 会诱使
 * 再写一次 `?? '#id'` 兜底 —— 那正是业主要求⑨点名的缺陷形态。
 */
export interface RouteDto extends Omit<RouteDtoRaw, 'is_active' | 'channel_id' | 'vendor_model_id' | 'channel_slug'> {
  is_active: boolean
  channel_id: number
  vendor_model_id: string
  channel_slug: string
}

/** PRISM_V1 D5:上游维度分组聚合(/admin/usage/summary?group_by=…) */
export interface GroupSummaryDto {
  id: number | null
  name: string | null
  calls: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  /** APEX_V1 D4:缓存命中聚合(totals 轨同口径补齐分组态) */
  cached_tokens: number
  success_count: number
  error_count: number
  /** 分母 0 = null(UNTRITRIUM 批4) */
  success_rate: number | null
  cost: number
  /** INDIUM_V1 D10(V219):占比 = 后端 share 窗口式直出(分母 = 全部分组),前端零自算 */
  share: number
}

/** PRISM_V1 D7:内置主题槽样例(查看面;subject 品牌已替换,html = 完整文档) */
export interface MailThemeSlotDto {
  purpose: string
  locale: string
  subject: string
  html: string
  txt: string
}


export interface ApiKeyBatchResult {
  action: string
  deleted: number
  requested: number
}

export interface AdminUserRow {
  user: UserPublic
  token_version: number
  /** WO-120 令③：列表行携带钱包余额（批量 IN 查询出参；缺省按 0 呈现）。 */
  wallet?: { balance: number }
}

export interface AdminUsersPage {
  users: AdminUserRow[]
  total: number
  page: number
  page_size: number
}

/**
 * FERRUM_V1 D8(令⑨⑫):账单方向维。
 * `consumed` = 我作为消费者的调用;`produced` = 我作为生产者的收入腿;
 * `all` = 两向合一(仅摘要面支持,明细面同样受理并按行归属派生)。
 */
export type UsageDirection = 'consumed' | 'produced' | 'called' | 'all'

/**
 * 用量明细行(管理端 `/api/v1/admin/usage/logs` 全列;用户端 `/api/v1/usage/logs` 为白名单投影)。
 *
 * STRATUM_V1 D3(业主要求③):`/v1` 腿不再下发上游归因与内部自增 FK ⇒ 这些列在用户
 * 轨**缺席**(不是 null),故标可选;新增列默认不进用户轨(允许清单在服务端)。
 */
export interface CallLogDto {
  id: number
  request_id: string
  user_id?: number | string
  /** PORTAL_V2 §5.3:sk- 调用的密钥归因(JWT 为 null;仅管理端出参) */
  api_key_id?: number | null
  /** 派生列(LEFT JOIN api_keys);JWT/已删密钥为 null */
  api_key_name: string | null
  virtual_model_id?: number | null
  physical_model_id?: number | null
  /** STRATUM D3:上游归因(PRISM D5;仅管理端出参) */
  channel_id?: number | null
  credential_id?: number | null
  channel_slug?: string | null
  /** THALLIUM_V1 D6.1(V248):渠道所挂厂商图标键(manifest 声明,服务端注入;
   *  仅管理端出参;null/缺省 = 无声明不渲染) */
  channel_vendor_icon?: string | null
  /** XENON_V1 D10/V257:该行落账时冻结的模型厂商归一键(`call_logs.model_vendor`,
   *  迁移 060;`shared::modelvendor` 闭集分类器单源派生)。哨兵 other/unknown */
  model_vendor?: string | null
  credential_label?: string | null
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  /** PORTAL_V2 §5.3 落库;CALIBER_V1 D3:参与缓存拆分计费 */
  cached_tokens: number
  /** GRANITE_V1 D10:客户端真实 IP(trust_proxy 信任边界解析;空串 = 未知) */
  client_ip: string
  /** FLEROVIUM_V1 D1(令④);WO-155 T3:记录类型 = 账务腿事实
   * (`consumption` | `production`);自有凭证直呼 = consumption + 归属 own。 */
  record_type: 'consumption' | 'production'
  /** 原价不可可靠追溯的历史行显式 null。 */
  list: number | null
  /** 本行适用倍率(消费 = 出售;生产 = 收购;1 = 1×) */
  multiplier: number
  /** 折后应结额(消费 = 应扣;生产 = 应收) */
  quote: number
  /** 实付/实收(钱包域只读投影;null = 未结算) */
  paid?: number | null
  received?: number | null
  /** 欠额(平台应收切片;0 = 无欠额) */
  unbilled?: number
  /** 令③:交易对手方恒为平台(呈现证据) */
  counterparty?: 'platform'
  /** FERRUM_V1 D8:该行在**我的账单**里的方向(用户面 `/api/v1/usage/logs` 必到;
   *  管理面全列无此维,故标可选)。FLEROVIUM D4 起由 record_type 直派生。 */
  direction?: Exclude<UsageDirection, 'all'>
  /** 结算状态闭集(UNBIHEXIUM_V1 D5:单源 = `lib/callFacts.ts`,⇄ 迁移 134/145/151 CHECK) */
  settlement_status?: SettlementStatus
  payer_kind?: PayerKind
  payee_kind?: PayerKind
  /** 15D D02:请求计费模式(per_token/per_request;存量行可能为空) */
  billing_mode?: string | null
  latency_ms: number | null
  /** HORIZON_V1 D11:首 Token 延迟(仅流式行有值;非流式/图片 null → 前端呈现 —,禁 0) */
  ttft_ms: number | null
  /** OSMIUM_V1 D10(迁移 041):端到端耗时 = 网关受理→落账(存量行 null) */
  duration_ms: number | null
  status: 'success' | 'error' | null
  /** 用户面只出四态（queued/requesting/responding/completed）；管理面可能仍带内部六态。 */
  phase: 'queued' | 'matching' | 'requesting' | 'retrying' | 'responding' | 'settling' | 'completed' | null
  attempt_no: number | null
  finished_at: string | null
  started_at_source: 'captured' | 'derived' | 'unknown'
  error_message: string | null
  /** BARIUM_V1 D3(TG09/迁移 142):网关→用户响应码(落定码语义 = TERMS §25;
   * 用户面白名单已放行 —— 码属用户可见事实,归因五件仍仅管理端);null = 码未知 */
  http_status: number | null
  created_at: string
  /** 令④(第一百一十九次):受理锚点 —— 两型与进行时快照同一时间轴(排序键)。
   *  147 前存量行 = created_at - duration(服务端回填);缺省 = 回落 created_at。 */
  started_at?: string
  virtual_model_name: string | null
  /** STRATUM D3:上游模型 wire 名(physical_models.vendor_model_id;仅管理端出参) */
  physical_model_name?: string | null
  /** 令③⑧:调用方用户名(LEFT JOIN users;两页同列;用户面 = 本人) */
  username?: string | null
  // ── CADMIUM_V1 R4:失败归因五列(仅管理端出参;用户面 V146 白名单零下发)──
  error_code?: string | null
  /** UNBIHEXIUM_V1 D5:闭集单源 = `lib/callFacts.ts`(⇄ `hermes_router_usage::ERROR_SOURCES`) */
  error_source?: ErrorSource | null
  upstream_status?: number | null
  /** HYDRARGYUM_V1 D7b(第七十次业主令③ / 审计 V-016):上游错误**原文**
   * (完整 error 对象 JSON,不截断)。与上面三枚同律:仅管理端出参,
   * 用户面白名单(`user_usage_rows`)不收 —— 上游原话是运维事实。 */
  upstream_detail?: string | null
  user_agent?: string
  upstream_request_id?: string | null
  /** SELENIUM_V1 D5(054/V177):请求三伴随(用户面白名单已收录) */
  request_path?: string
  /** UNTRITRIUM 批3R(追加令②/Q7 改判):出站端点**路径真值**(写侧
   *  `upstream_path` 尝试开站落库 = 接入点含腿前缀 path 段 + RC 脚手架单源;
   *  管理+用户双面出参;null = 未出站/存量行 —— base_url 语义退役,商业机密) */
  upstream_endpoint?: string | null
  stream?: number | null
  reasoning_effort?: string | null
  /** GALLIUM_V1 D9(048):估算诚实位(1 = 任一 token 值经估算档补全) */
  usage_estimated?: number
  /** GALLIUM_V1 D2(业主令②):用户面二值责任位(client|server|null;仅 /v1 出参) */
  failure_domain?: 'client' | 'server' | null
}

/** MOSCOVIUM_V1 D5(令①):撮合尝试轨迹行(`call_matches`;失败尝试零资金)。 */
/** GA-02 同律:`upstream_status` = 归因位仅管理端出参(用户面缺席) */
export interface CallMatchDto {
  attempt_no: number
  outcome: 'matched' | 'failed'
  upstream_status?: number | null
  failure_class: string | null
  started_at: string
  elapsed_ms: number | null
}

export interface CallMatchesDto {
  request_id: string
  attempts: CallMatchDto[]
  total: number
}

/** GALLIUM_V1 D6:`GET /admin/usage/sources` 失败分诊聚合(六值恒六行,V151) */
export interface UsageSourceRow {
  source: string
  calls: number
}

export interface UsageSourcesDto {
  sources: UsageSourceRow[]
  /** error_source 为 NULL 的失败行(045 前存量,不可回填,R-07) */
  unattributed: number
  /** GALLIUM_V1 D10:保护性拒绝合计(限流/额度/并发;M-P 扣除量的可见性位,ADR-G2) */
  protection_rejected: number
  /** UNTRITRIUM 批4(令⑪):计费扣除合计(上游账号态;M-P 扣除量的可见性位) */
  provider_billing: number
}

/** PLATINUM_V2 D2/D4:模型目录事实行(描述性元数据,不参与准入)。 */
export interface CatalogEntryDto {
  normalized_id: string
  canonical_id: string | null
  vendor_key: string | null
  family_key: string | null
  display_name: string | null
  context_window: number | null
  max_output_tokens: number | null
  input_modalities: string[]
  output_modalities: string[]
  reasoning: boolean | null
  reasoning_efforts: string[]
  release_date: string | null
  deprecated: boolean
  source: string
  source_ref: string | null
  source_priority: number
  confidence: number | null
  fetched_at: number | null
  updated_at: number | null
}

export interface CatalogListDto {
  data: CatalogEntryDto[]
  page: number
  page_size: number
}

/** 公共模型标签库项(平台模型多选引用;候选集唯一来源)。 */
export interface ModelTagDto {
  id: number
  name: string
  color: string | null
  sort_order: number
  is_active: boolean
  created_at?: number
}

export interface ModelTagEnvelope { model_tag: ModelTagDto }
export interface ModelTagList { model_tags: ModelTagDto[] }

export interface CatalogSourceDto {
  kind: string
  enabled: boolean
  url: string | null
  priority: number
  unit: string | null
  parser: string | null
  last_run_at: number | null
  last_error: string | null
}

export interface CatalogSyncResultDto {
  source: string
  updated: number
}

/** ROENTGENIUM TG08(E365):目录快照回退出参(合并路径重放读数;
 *  运行史 `catalog:restore:{id}` 同读数;人工覆盖恒胜)。 */
export interface CatalogSnapshotRestoreDto {
  restored_from: number
  updated: number
  added: number
}

/** `GET /admin/catalog/sources` 的列表信封(`{data:[…]}`,无分页)。 */
export interface CatalogSourcesEnvelope { data: CatalogSourceDto[] }

/** PLATINUM_V2 D6:速度 / 首字聚合(和除口径;两档门槛见 ADR-PT-07)。 */
export interface UsageSpeedBucket {
  samples: number
  output_tokens: number
  /** 精确档 = Σ(latency−ttft);估算档 = Σ latency */
  generation_ms?: number
  duration_ms?: number
  tokens_per_second: number | null
  first_token_samples: number
  first_token_median_ms: number | null
}

export interface UsageSpeedDto {
  from: number
  to: number
  exact: UsageSpeedBucket
  estimated: UsageSpeedBucket
  formula: string
}

export interface UsageByModel {
  virtual_model_id: number
  model: string
  calls: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  success_count: number
  error_count: number
  /** 分母 0 = null(UNTRITRIUM 批4) */
  success_rate: number | null
  cost: number
}

export interface UsageTimeseriesPoint {
  date: string
  calls: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  cached_tokens: number
  success_count: number
  error_count: number
  /** UNTRITRIUM 批4(令⑪):三扣除量并列可见(用户面服务端剥离) */
  client_failure_count?: number
  protection_rejected_calls?: number
  billing_error_calls?: number
  /** 分母 0 = null(UNTRITRIUM 批4;空桶补点同判) */
  success_rate: number | null
  cost: number
}

/** FULL_V1 G-3:按日桶时间序列(空日补零) */
export interface UsageTimeseries {
  days: number
  points: UsageTimeseriesPoint[]
}

/** UNBITRIUM_V1 D1:Anthropic count_tokens 响应(VS-37 承载位;E021a)。 */
export interface AnthropicCountTokens {
  input_tokens: number
}

/** UNBITRIUM_V1 D1:Gemini count_tokens 响应(E206a)。 */
export interface GeminiCountTokens {
  totalTokens: number
}

export interface UsageSummary {
  calls: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  /** CALIBER_V1:缓存命中聚合(计费维度) */
  cached_tokens: number
  success_count: number
  error_count: number
  /** GALLIUM_V1 D2:客户端主责失败数(用户视角「我自己的取消/参数错」明示位)。
   *  GERMANIUM_V1 D4(业主令②):责任划分参数不出 /v1 ⇒ 用户面服务端剥离
   *  (管理面恒有;UNTRITRIUM 批4 KPI 扣除副行取数位)。 */
  client_failure_count?: number
  /** GALLIUM_V1 D2/V154:缓存命中率(后端报表轨单点;零流量 0.0) */
  cache_hit_rate: number
  /** UNTRITRIUM 批4(令⑪):两枚扣除量并列可见(用户面服务端剥离) */
  protection_rejected_calls?: number
  billing_error_calls?: number
  /** 分母 0 = null(UNTRITRIUM 批4) */
  success_rate: number | null
  active_days: number
  /** WO-141 令⑦:窗口内单日 Token 峰值(本地日桶 MAX) */
  peak_tokens: number
  /** CALL_LEDGER_DECOUPLE_V1:窗口内单日请求峰值(与 peak_tokens 同口径) */
  peak_requests: number
  /** WO-141 令⑧:窗口去重活跃用户数(管理面;用户面服务端剥离) */
  active_users?: number
  /** WO-141 令⑧:单日活跃用户峰值(管理面;用户面服务端剥离) */
  peak_active_users?: number
  cost: number
  /** WO-149 令③(业主令③):流量计量(字节)—— 上行 = 请求体,下行 = 网关下发 */
  upstream_bytes: number
  downstream_bytes: number
  by_model: UsageByModel[]
}

/** WO-151(业主令②):summary 的 `direction=all`(含缺省)响应**信封** ——
 *  端点 JSON 形态(三向腿 + `total` 调用侧全量,消费 + own,生产行不计防双计),
 *  **非** Rust `UsageSummary` 结构体镜像(单形字段在信封顶层不出现);
 *  取数单源 = `lib/usage.ts::summaryCallSide`。 */
export interface UsageSummaryEnvelope {
  object: 'summary'
  direction: 'all'
  consumed: UsageSummary
  produced: UsageSummary
  called: UsageSummary
  total: UsageSummary
}

/** WO-164 令③:调试模式状态/列表/详情。 */
export interface DebugCaptureStatus {
  enabled: boolean
  limit: number
  body_max_kb: number
  total_mb: number
  count: number
  bytes: number
}

export interface DebugCaptureMeta {
  id: number
  request_id: string
  created_at: number
  method: string
  path: string
  status: number
  body_bytes: number
  request_truncated: boolean
  response_truncated: boolean
}

export interface DebugCaptureList {
  data: DebugCaptureMeta[]
  total: number
  bytes: number
}

export interface DebugCaptureDetail {
  id: number
  request_id: string
  created_at: number
  method: string
  path: string
  request_headers: Record<string, string[]>
  request_body: string
  request_truncated: boolean
  upstream_status: number | null
  response_headers: Record<string, string[]>
  response_body: string
  response_truncated: boolean
  body_bytes: number
}

/** WO-164 令③:调试报文清理结果。 */
export interface DebugCleanupDto {
  ok: boolean
  deleted: number
}

/** WO-164 令④:元数据同步逐条报告(歧义/未匹配不静默)。 */
export interface ModelMetadataSyncSample {
  model: string
  anchor: string | null
  status: 'matched' | 'skipped_locked' | 'ambiguous' | 'unmatched' | 'no_route'
  catalog_ids: string[]
}

export interface ModelMetadataSyncReport {
  total: number
  matched: number
  applied: number
  skipped_locked: number
  ambiguous: number
  unmatched: number
  samples: ModelMetadataSyncSample[]
}

/** WO-164 令⑦:法务页(隐私政策/服务条款)。 */
export type LegalKind = 'privacy' | 'terms'

export interface LegalPublicDto {
  kind: LegalKind
  lang: string
  content: string
}

export interface LegalAdminBlock {
  enabled: boolean
  content: Record<string, string>
}

export interface LegalAdminState {
  privacy: LegalAdminBlock
  terms: LegalAdminBlock
}

/** `/api/v1/v1/models` 条目 = 官方 OpenAI Model 对象四字段(VERTEX_V1 D1/D2);
 *  旧非标扩展 shutdown_date / supported_protocols / 模态声明全部退役。 */
export interface GatewayModel {
  id: string
  object: 'model'
  created: number
  owned_by: string
}

/** GERMANIUM_V1 D5(业主令③):自有目录面的富化行(方言面 `/api/v1/v1/models` 四字段不动)。 */
export interface CatalogModelDto {
  id: number
  name: string
  description: string
  input_price: number
  output_price: number
  cache_price: number
  cache_write_price?: number
  /** FLEROVIUM_V1 D6(令⑥):原价(与有效价并排呈现;倍率 1 时二者相等) */
  base_input_price?: number
  base_output_price?: number
  base_cache_price?: number
  base_cache_write_price?: number
  /** 出售倍率(十进制;1 = 1×) */
  sale_multiplier?: number
  /** 15D D02:双计价(per_request 主显按次价;三价仅观测) */
  pricing_mode: PricingMode
  price_per_request: number
  /** 按次原价(FLEROVIUM D6:原价划线用) */
  base_price_per_request?: number
  /** COBALT_V1 D14(V355):档位直出(旧 price_multiplier 随计价单轨化退役) */
  model_tier: ModelTier
  /** FRANCIUM_V1 D2(令①):展示元数据(不参与路由/计费;可空 = 平台未登记)。 */
  context_window?: number | null
  max_output_tokens?: number | null
  /** WO-164 令④⑤:目录同步模态 + 管理员自由标签(公开面展示/筛选)。 */
  input_modalities?: string[]
  output_modalities?: string[]
  tags?: string[]
  /** 厂商归因闭集键与权威展示名(`other`/`unknown` 为空串)。 */
  vendor_key?: string
  vendor_display_name?: string
  /** ASTATINE_V1 D9：`view=selectable` 时服务端剥离（消费角色不可见）。 */
  availability?: { legs_routable: number; legs_total: number }
  /** WO-126 令⑥:窗口平均延迟 ms(服务端 rollup 聚合,迁移 158;null = 零读数);
   *  `view=selectable` 时服务端剥离。 */
  latency_ms?: number | null
  /** WO-126 令⑥:窗口吞吐 tokens/s(Σcompletion/Σlatency×1000;null = 零读数);
   *  `view=selectable` 时服务端剥离。 */
  throughput_tps?: number | null
  requests: number
  success_rate: number
  /**
   * ZINC_V1 D5（令⑥；ADR-ZN-04）：**服务端单源四态**。
   * 前端只做映射渲染，零阈值、零成功率算术（AC-20 静态扫描守）。
   * `unknown` = 样本不足（不得渲染成「0% 成功率」）。
   */
  /** ASTATINE_V1 D9：`view=selectable` 时服务端剥离。UNTRITRIUM 批4(令⑫a):
   *  窗口小时化 `window_hours`;分母 0 ⇒ success_rate null。 */
  status?: {
    state: 'healthy' | 'flapping' | 'down' | 'unknown'
    window_hours: number
    calls: number
    success_rate: number | null
    legs_routable: number
    legs_total: number
  }
  /**
   * BERKELIUM_V1 D7(令⑥):Uptime **行内嵌**(与目录同帧到达,零第二请求)。
   * UNTRIHEXIUM_V1 令⑨(2026-11-19,改判 IODINE D1/D7 目录面):随 `window_hours`
   * 同窗 —— ≤48h `grain=hour` 小时桶 / >48h `grain=day` 日桶;summary 键粒度
   * 中性;`view=selectable` 时服务端剥离(可用性面只住目录)。
   */
  uptime?: {
    grain: 'hour' | 'day'
    window_hours: number
    window_days: number | null
    /** UNQUADUNIUM_V1 令⑤:窗口真实起止(epoch 秒;前端按窗口均分 N 槽) */
    window_start?: number
    window_end?: number
    buckets: UptimeBucketDto[]
    summary: UptimeSummaryDto
  }
  is_active: boolean
}
export interface CatalogModelsDto {
  object: 'list'
  /** UNTRITRIUM 批4(令⑫a):目录指标窗(小时),接替 window_days */
  window_hours: number
  /** ZINC_V1 D4（ADR-ZN-03）：`platform` = 目录面（全量活跃平台模型），
   *  与方言面 `/api/v1/v1/models`（可服务集）**不是同一集合** —— 出参自述，判据读它。 */
  scope: 'platform' | 'selectable'
  data: CatalogModelDto[]
  total: number
}

/** BROMINE_V1 D3（令①）：单个日桶（服务端已判定 state，前端零阈值）。 */
export interface UptimeBucketDto {
  /** UTC 日界 `YYYY-MM-DD` */
  date: string
  /** UNQUADUNIUM_V1 令⑤:桶起止(epoch 秒;缺省 = 老服务端,前端退化为顺序映射) */
  start_epoch?: number
  end_epoch?: number
  calls: number
  /** 分母 0 ⇒ null(UNTRITRIUM 批4) */
  success_rate: number | null
  state: 'healthy' | 'flapping' | 'down' | 'unknown'
}

export interface UptimeSummaryDto {
  /** UNTRIHEXIUM_V1 令⑨:键粒度中性(healthy/observed;粒度自述 = uptime.grain) */
  healthy: number
  flapping: number
  down: number
  unknown: number
  observed: number
  uptime_ratio: number
}

/** BERKELIUM_V1 D7(令⑥):独立 uptime 端点退役 —— 日桶随目录行内嵌
 *  (`CatalogModelDto.uptime`);`UptimeModelDto`/`CatalogUptimeDto` 随端点物理删除。 */

export interface Paged<T> {
  items: T[]
  total: number
  page: number
  pageSize: number
}

// ─── 邀请域(RUTHENIUM_V1 D11;V95 关系事务域)──────────────────────────────

/** VANADIUM_V1 D4(V114):管理端唯一形态 = 只读邀请关系台账(零码面) */
export interface InviteRelationDto {
  id: number
  inviter_user_id: string
  inviter_username: string
  invitee_user_id: string
  invitee_username: string
  // V2:出参 RFC3339 派生
  created_at: string
}

export interface InviteRelationPageDto {
  relations: InviteRelationDto[]
  total: number
  page: number
  page_size: number
}

/** 用户面:个人码 + 受邀名单 */
export interface MyInvitesDto {
  invite: {
    code: string
    used_count: number
    is_enabled: boolean
  }
  relations: Array<{ invitee_user_id: string, username: string | null, created_at: string }>
}

/** 邮件投递记录行(TERRA_V1 D3/VM-04;出参**零载荷字段** —— 密文不外泄。
 *  UNTRISEPTIUM_V1 令⑤:+ to_addr/from_addr 明文运维元数据(旧行 NULL) */
export interface MailOutboxRow {
  id: string
  status: 'queued' | 'sent' | 'dead'
  attempts: number
  last_error: string | null
  // V2:出参一律 RFC3339(整数列只在库里,不外泄)
  created_at: string
  next_attempt_at: string
  sent_at: string | null
  to_addr: string | null
  from_addr: string | null
}

export interface MailOutboxPage {
  outbox: MailOutboxRow[]
  counts: Array<{ status: MailOutboxRow['status'], count: number }>
  total: number
  page: number
  page_size: number
  retain_secs: number
}

/** UNQUADUNIUM_V1 令④:邮箱域名分布(规则匹配;「分布数据」图表与识别管理同源) */
export interface EmailDomainRow {
  domain: string
  /** 稳定提供商键(规则 slug;未命中 = other) */
  provider: string
  /** 提供商展示名(规则行 display_name;未命中 = 空串 ⇒ 呈现层回落 other 词条) */
  label: string
  count: number
  ratio: number
}

export interface EmailDomainStatsDto {
  /** 全量用户数(分母 = 全量;未绑定也计入) */
  total: number
  /** 未绑定邮箱用户数(图表独立一类) */
  no_email: number
  /** 逐域名明细(计数降序、同数按域名稳定序) */
  domains: EmailDomainRow[]
  /** 提供商聚合(图表分段;仅保有量段,计数降序) */
  providers: Array<{ provider: string, label: string, count: number, ratio: number }>
}

/** MAGNESIUM_V1 D5:用户域分析(增长/活跃/邮箱/第三方;一次请求四维并出) */
export interface AdminUserAnalyticsDto {
  /** 窗口天数(7/30/90) */
  days: number
  /** 窗口起止日(UTC `YYYY-MM-DD`,含首含尾) */
  from: string
  to: string
  /** 区间新增用户总数(逐日新增之和;注册唯一,可求和) */
  new_users_total: number
  /** 区间活跃用户数(窗口级去重;跨日不可求和) */
  active_users_window: number
  /** 逐日增长(缺日补零;total_users = 截至当日累计) */
  growth: Array<{ date: string, new_users: number, total_users: number }>
  /** 逐日活跃(缺日补零;当日 call_logs 去重) */
  activity: Array<{ date: string, active_users: number }>
  email: {
    total: number
    with_email_verified: number
    with_email_unverified: number
    without_email: number
  }
  oauth: {
    bound_users: number
    unbound_users: number
    providers: Array<{ provider: string, label: string, users: number }>
  }
}

/** `DELETE /admin/mail-outbox/purge` 出参(TERRA_V1 D3;VS-34a 形状归 types.ts) */
export interface MailOutboxPurgeEnvelope {
  ok: boolean
  purged: number
}

/** G-AP1 规划中的 API key DTO（后端落地前仅用于页面契约展示） */
export interface ApiKeyDto {
  id: number
  name: string
  key_prefix: string
  /** CRAFT_V1 D12: 密钥体尾 4 位(中省略右半段;存量 null 降级 key_prefix…) */
  key_suffix: string | null
  /** OSMIUM_V1 D2(业主要求② · 不变量 V65):列表/写响应一律只出**掩码轨**
   *  (`{key_prefix}…{key_suffix}`,由既有两列派生,零解密)。明文完整串的唯一出口
   *  = `GET /v1/keys/{id}/reveal`(本人域),本令改判 RHODIUM_V1 D6 的「列表直显」。 */
  key_masked: string
  created_at: string
  last_used_at: string | null
  /** 启停位(RECTIFY_V1 D5;RECTIFY_V2 D3:revoke 列已物理删除,唯一状态轴) */
  is_active: boolean
}

// ─── PORTAL_V1 §6/§8:密钥回看、系统设置、用量报表 ──────────────────────────

/** GET /v1/keys 响应:列表 + 运行时配额(PORTAL_V1 D4) */
export interface ApiKeysPage {
  keys: ApiKeyDto[]
  limit: number
  used: number
}

/** `GET /v1/keys/{id}/reveal` 的响应类型随 RHODIUM_V1 D6 退役:
 *  前端零消费方(列表行已直显明文);后端端点保留供运维/CLI 使用。 */

/** GET /admin/settings 响应 */
export interface SystemSettings {
  max_api_keys_per_user: number
  /** RECTIFY_V3 D6:功能四开关(缺省 true/true/true/false) */
  registration_enabled: boolean
  login_password_enabled: boolean
  /** 业主令②:邮箱验证码登录(缺省 false) */
  email_otp_login_enabled: boolean
  /** HARMONY_V1 D8:OAuth 建号总闸(缺省 true;与站内注册门解耦) */
  oauth_signup_enabled: boolean
  /** OBSIDIAN_V2 要求⑩:第三方账号解绑总闸(缺省 false = 关闭自助解绑) */
  oauth_unbind_enabled: boolean
  email_enabled: boolean
  email_verification_enabled: boolean
  /** PORTAL_V3 D10:API 密钥前缀(默认 sk;仅影响此后生成的密钥) */
  api_key_prefix: string
   /** CRAFT_V1 D11:品牌名(缺省 = 出厂品牌) */
  brand_name: string
  /** IRIDIUM_V1 D5:品牌色(`#RRGGBB`);空串 = 未设置(CSS 出厂色) */
  brand_color: string
  /** UNBIOCTIUM_V1 批5 U5-1(业主令⑦):模型数据同步器两轨自动同步四键(缺省 false/6/false/24) */
  price_auto_sync_enabled?: boolean
  price_sync_interval_hours?: number
  catalog_auto_sync_enabled?: boolean
  catalog_sync_interval_hours?: number
  /** CALIBER_V1 D7:协议转换开关(默认停用) */
  protocol_conversion_enabled: boolean
  /** WO-141 令⑤:响应压缩开关(gzip/brotli;默认启用) */
  response_compression_enabled: boolean
  /** SAMARIUM_V1 D5/D6:协议注册表 × 逐协议启停(wire 名 → 状态;缺行 = 启用) */
  protocols?: Record<string, { enabled: boolean, ingress_prefix: string }>
  // CADMIUM_V1 R8:非流式响应是否携 `X-Upstream-Model`(上游自报的应答模型名)
  expose_upstream_model: boolean
  // ZIRCONIUM_V1 D1 / MOLYBDENUM_V1 D18:/v1/analytics/* 是否对全体登录用户开放
  usage_analytics_public: boolean
  // SUMMIT_V1 D1:rate_limit_rpm/tpm 系统默认速率键退役(限额唯一事实源 = 订阅计划)
  /** HARMONY_V1 D9:auth 面 per-IP 节流(0 = 不限,缺省 30) */
  auth_rate_limit_rpm: number
  /** APOGEE_V1 D4.3:JWT 会话 TTL(access 60..=86400 / refresh 3600..=2592000 秒;新签发即生效) */
  jwt_access_ttl_secs: number
  jwt_refresh_ttl_secs: number
  /** APOGEE_V1 D6.2:上游超时注入链(前三键每请求/每流建立读库即时生效;
   * connect 键 = 启动生效档,PUT 附 `restart_required`) */
  upstream_request_timeout_secs: number
  upstream_list_timeout_secs: number
  stream_idle_timeout_secs: number
  /** CADMIUM_V1 R5(V144):失败腿冷却时长(秒;0 = 关闭) */
  leg_cooldown_secs: number
  /** YTTRIUM_V1 D1.1(V233):单渠道尝试序列上限(1..=32;SILICON D7 补前端控件) */
  upstream_attempt_cap: number
  /** PRASEODYMIUM_V1 D3(ADR-P2):弹性参数键组(缺省 = 现状等值) */
  resilience_backoff_multiplier_permille?: number
  resilience_backoff_cap_secs?: number
  /** TELLURIUM_V1:冷却增长形态(默认 linear = N/2N/3N)。 */
  resilience_backoff_growth?: 'linear' | 'exponential'
  /** TELLURIUM_V1:连续冷却达到该次数即熔断(默认 5)。 */
  resilience_max_cooldowns?: number
  resilience_failure_threshold?: number
  resilience_half_open_probes?: number
  /** FERRUM_V1(INV-2 补面):错误率熔断三键(GET 响应字段;PUT 入参见 settingsApi) */
  resilience_error_rate_window_secs?: number
  resilience_error_rate_min_samples?: number
  resilience_error_rate_threshold_permille?: number
  /** PRASEODYMIUM_V1 D4(ADR-P5):重试预算栈 */
  retry_same_leg_max?: number
  retry_total_time_budget_ms?: number
  capacity_queue_wait_ms?: number
  capacity_queue_max_waiters?: number
  /** 容量失败后的本地短 TTL 繁忙标记(秒;0 = 关闭) */
  capacity_busy_ttl_secs?: number
  rematch_max_attempts?: number
  rematch_on_empty?: boolean
  /** PRASEODYMIUM_V1 D6(ADR-P3):归因规则表启用位 */
  attribution_rules_enabled?: number
  /** UNQUADPENTIUM_V1 令⑤:估算用量计费开关(缺省开)。 */
  billing_bill_estimated_usage?: number
  /** PRASEODYMIUM_V1 D7(ADR-P6):决策链采样率(千分;1000 = 1.0) */
  decision_sample_rate_permille?: number
  /** SILICON_V1 D7/V272:账户级登录防爆破三键(失败阈值 / 延迟窗上限 / 步长基数;
   * 任一为 0 = 关闭该闸)。旧形态只有前两键且**不可见不可改**,步长基数更是裸常量。 */
  login_throttle_max_fails: number
  login_throttle_max_delay_secs: number
  login_throttle_base_delay_secs: number
  /** APOGEE_V1 D6.2:连接超时(启动生效档;PUT 附 `restart_required`) */
  upstream_connect_timeout_secs: number
  /** APOGEE_V1 D6.1:容量 / 查询 / 计划域键(全管理员可控;
   * `body_limit_mb_*` 为启动生效档 —— PUT 附 `restart_required`) */
  body_limit_mb_gateway: number
  body_limit_mb_api: number
  batch_limit: number
  page_size_max: number
  group_summary_limit: number
  by_model_limit: number
  usage_max_range_days: number
  /** HYDRARGYUM_V1 D4(令① / L-12/L-16):读侧容量硬顶三键(原为代码常量;
   * 出厂 172800 秒 / 7 天 / 10 条 ⇒ 逐字不变,只是从「不可见」变「可管」)。 */
  analytics_hour_max_window_secs: number
  /** UNTRITRIUM 批4(令⑫a):目录指标窗(小时,1..=2160,默认 3),接替 catalog_window_days */
  catalog_window_hours: number
  ingress_lines_max: number
  /** IODINE_V1 D1/D7（令①⑤）：Uptime 窗口（1..=90，默认 30）与
   *  每用户上游连接上限（1..=100，默认 1）。 */
  uptime_window_days: number
  /* POLONIUM_V1 D8(第七十二次业主令⑥):预扣制四键(总开关 + TTL + 估算两枚)已随
     预扣制整链退役 —— 迁移 2014 清算设置行、后端读取器与出参同批删除;
     准入改为**只读**余额检查,结算改为单次条件扣款(ADR-PO-06)。 */
  /** BISMUTH_V1 / TELLUR_V1:支付域七键(四端对等 —— 定义/读取/PUT 校验/本页回读 + 控件)。
   * `payment_cny_per_usd_micros` = 人民币通道固定折算率(micro 口径,率 × 1e6;0 = 未配置
   * ⇒ CNY 通道建单 400 `payment_fx_unconfigured`,不猜率、不静默 1:1)。 */
  // WO-153 令②:收款总闸 `payment_enabled` 退役(充值入口闸 `topup_enabled` = 唯一开关)
  // UNTRIHEXIUM_V1 令⑪:调用资金冻结(2087 播种 true/900)
  wallet_hold_enabled: boolean
  wallet_hold_ttl_secs: number
  /** URANIUM_V1 D3(业主第九十一次令⑤):充/提入口启停(缺行 = 启用) */
  topup_enabled: boolean
  withdraw_enabled: boolean
  payment_order_ttl_secs: number
  /** WO-156:支付风控四键 */
  payment_max_pending_orders: number
  payment_create_rpm: number
  payment_notify_rpm: number
  payment_daily_limit_usd: number
  payment_topup_min_usd: number
  payment_topup_max_usd: number
  payment_request_timeout_secs: number
  payment_cny_per_usd_micros: number
  // RHODIUM_V1 D11(要求⑪):账号年龄门槛改按平台(oauth_providers.config),
  // 全局两键 oauth_signup_min_account_age_days / subscription_min_… 已退役。
  oauth_state_ttl_secs: number
  /** APOGEE_V1 D5:受信代理 CIDR(逗号/换行分隔;写后热重建) */
  trusted_proxy_cidrs: string
  /** GRANITE_V1 D12:身份策略(边界单源见 `PublicValidationDto`) */
  username_min_length: number
  username_max_length: number
  username_charset: UsernameCharsetKind
  password_min_length: number
  password_max_length: number
  password_require_upper: boolean
  password_require_lower: boolean
  password_require_digit: boolean
  password_require_symbol: boolean
  /** MERIDIAN_V1 D8:邮箱准入(策略档位 + 白/黑名单原文 + 两开关) */
  email_domain_policy: 'off' | 'whitelist' | 'blacklist'
  email_domain_whitelist: string
  email_domain_blacklist: string
  email_block_disposable: boolean
  email_reject_aliases: boolean
  /** ZENITH D15:验证码策略(可选 = 兼容未升级后端;缺省 6/600/60/10/5) */
  verification_code_length?: number
  verification_code_ttl_secs?: number
  verification_resend_interval_secs?: number
  verification_daily_limit?: number
  verification_max_attempts?: number
  /** ORION_V1 D14:推理响应文案(当前生效值;内置标准 = 未定制) */
  error_messages?: ErrorMessages
  /** HORIZON_V1 D5(NM-35):数值键合法域 + 缺省快照 —— 管理台「范围/默认值」
   *  文案一律插值本快照(键 = settings 键名),词典内禁再复述数字。
   *  事实源 = Rust `db::settings::GATEWAY_NUMERIC_BOUNDS ∪ account::NUMERIC_BOUNDS` */
  bounds?: Partial<Record<SettingsNumericKey, SettingBound>>
  /** APOGEE_V1 D6.1:PUT 响应专有 —— 写中「启动生效档」键
   * (body_limit_mb_* / upstream_connect_timeout_secs)时置 true,
   * 提示须重启方生效(GET 响应不含) */
  restart_required?: boolean
  updated_at: string
  /** RUTHENIUM_V1 D11:邀请机制总闸 */
  invite_enabled?: boolean
  /** INVITE_REQUIRED_V1:邀请码必填 */
  invite_required?: boolean
  /** OPAL_V1 D4:公开门户首页总闸(063 播种 true) */
  landing_enabled?: boolean
  /** OPAL_V1 D7:生态图鉴公网开放总闸(063 播种 false;开 ⇒ `/ecosystem` 匿名可达) */
  ecosystem_public?: boolean
  /** OPAL_V1 D7:排行榜公网开放总闸(063 播种 false;开 ⇒ 匿名面按两级 AND 放行) */
  rankings_public?: boolean
  /** STRONTIUM_V1 D6:模型列表免鉴权总闸(071 播种 false) */
  models_public?: boolean
  /** WO-164 令⑦:法务页启用闸(缺字段 = 未升级后端 ⇒ 停用) */
  legal_privacy_enabled?: boolean
  legal_terms_enabled?: boolean
  /** STRONTIUM_V1 D14:网站图标 URL(空串 = 项目出厂图标) */
  site_avatar_url?: string
  /** MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明(空串 = 未配置) */
  redeem_code_url?: string
  redeem_code_note?: string
  /** 令①(第一百一十九次):社群群组(空数组/缺字段 = 顶栏无群组菜单) */
  community_groups?: CommunityGroupDto[]
  /** WO-162 令⑤:公共页脚四键(匿名面下发;管理台可改) */
  footer_enabled: boolean
  footer_tagline: string
  footer_links: FooterLinkGroupDto[]
  footer_legal: string
}

/** 令①:社群群组条目(`kind` 闭集 = QQ / Telegram / 其他;`url` 恒 http(s)) */
export interface CommunityGroupDto {
  kind: 'qq' | 'telegram' | 'other'
  name: string
  url: string
}

/** ORION_V1 D14:推理响应文案键组(值 = 当前生效模板;占位符 {model}/{seconds}/
 * {limit}/{window}/{protocol};PUT 空串 = 恢复内置默认) */
export interface ErrorMessages {
  model_not_found: string
  model_no_route: string
  model_inactive: string
  /** CADMIUM_V1 R1:Offer 已下架(名字存在、计划内含、但管理员停用了该模型) */
  model_withdrawn: string
  protocol_unsupported: string
  api_key_disabled: string
  /** APOGEE_V1 D5(AP9):429 文案全谱补键 —— /auth/* 与 iam 面 IP 限流(占位 {seconds}) */
  auth_rate_limit: string
}

/** 驱动声明的可配置字段(APEX_V1 D7:管理台泛化渲染,前端零平台具名) */
export interface OAuthConfigFieldDto {
  key: string
  /** 内置英文兜底标签;前端优先查四语键 `oauth.field.${key}` */
  label: string
  kind: OAuthFieldKindLit | (string & {})
}

/** APEX_V1 D7:provider 声明元数据(/public/config 对象数组 + 管理卡共用) */
export interface OAuthProviderInfo {
  id: string
  display_name: string
  icon_key: string | null
  /** OSMIUM_V1 D13(V70):自建平台图标 URL(与 icon_key 同一 `<img>` 载体的第二来源;null = 走本地资产/兜底) */
  icon_url?: string | null,
  kind: OAuthProviderKindLit | (string & {})
}

/**
 * VANTAGE_V1 D6/D7(VO-11):互联页目录行 = 声明面 × 本人链接集(单请求联合,
 * 零前端 join)。`enabled=false` 行 = 已绑但平台当前不可用(管理员停用/凭据撤除),
 * 仍须呈现以便解绑。零令牌 / 零 scope 字段(V-4 边界:本系统只登记身份链接)。
 */
export interface OAuthDirectoryEntry extends OAuthProviderInfo {
  enabled: boolean
  linked: boolean
  identity: OAuthIdentityDto | null
}

/**
 * `GET /auth/oauth/directory` 响应(OBSIDIAN_V2 要求⑩增 `unbind_enabled` 位):
 * 目录行 + 服务端裁决的「自助解绑是否开放」⇒ 前端零自判,入口显隐与 403 门同源。
 */
export interface OAuthDirectory {
  providers: OAuthDirectoryEntry[]
  unbindEnabled: boolean
}

/**
 * CHROMA_V1 D4(业主要求④「支持管理员添加、启用、停用」):一条对外线路。
 * 旧形态是 `system_settings` 里的一个多行字符串(整块替换)⇒ 无 id、无启用位;
 * 升格为实体后「停用」才是可表达的动作(而非「删掉再存」)。
 */
export interface IngressLineDto {
  id: number
  /** 展示名(CHROMIUM_V1 D5/业主 R4;空串 = 未起名,呈现层回落 origin) */
  name: string
  /** 展示序(小者在前;057 起由管理员排序写入) */
  position: number
  /** origin 形态(`http(s)://host[:port]`,零路径) */
  origin: string
  /** 停用 = 不下发 `/api/v1/public/config`,用户在密钥页看不到也测不到 */
  is_enabled: boolean
  /** 管理员备注(纯展示,可空串) */
  note: string
  created_at: string
  updated_at: string
}

/**
 * GRANITE_V1 D13 / APEX_V1 D7:OAuth 提供方治理行(声明面 × 配置态;零密文回显)。
 *
 * HORIZON_V1 D4(NM-28):本类型曾**声明两次**(GRANITE 五字段版 + APEX 八字段版),
 * TS 接口声明合并 ⇒ 字段被静默并集(同一对象两个名称的最坏形)。现重复声明物理删除,
 * 并正名 `OAuthProviderAdminDto` 钉住「管理面」归属 —— 匿名面一律用
 * `OAuthProviderInfo`(VO-10 四字段裁剪),两型不重叠、不复用。
 */
export interface OAuthProviderAdminDto {
  provider: string
  kind: OAuthProviderKindLit | (string & {})
  display_name: string
  icon_key: string | null
  /** OSMIUM_V1 D13(V70):自建平台图标 URL(与 icon_key 同一 `<img>` 载体的第二来源;null = 走本地资产/兜底) */
  icon_url?: string | null,
  /** UNPENTENNIUM D1(业主令①):平台「创建 OAuth 应用」官方页直达(管理台外链;null/缺省 = 不渲染) */
  setup_url?: string | null
  config_fields: OAuthConfigFieldDto[]
  /** 声明参数现值(custom = 端点/映射全量;builtin = 实例覆盖位) */
  config: Record<string, unknown>
  client_id: string
  has_secret: boolean
  is_enabled: boolean
  configured: boolean
}

/** GRANITE_V1 D6:内置邮件主题 */export type MailThemeId = 'classic' | 'minimal' | 'bold'

/** GRANITE_V1 D7:场景级模板绑定 */
export interface MailTemplateBinding {
  purpose: 'register' | 'rebind_email' | 'password_reset'
  kind: 'builtin' | 'set'
  theme: string | null
  set_id: number | null
  set_name: string | null
}

/** 渠道凭据回看响应(管理员;PORTAL_V1 §6.2) */
export interface ChannelKeyReveal {
  id: number
  key: string
}

/** 用量点位**公共计量面**(时间桶字段按粒度分叉,见 `UsageDayPoint` / `UsageHourPoint`)。 */
export interface UsagePointMetrics {
  calls: number
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  cached_tokens: number
  success_count: number
  error_count: number
  /** UNTRITRIUM 批4(令⑪):三扣除量并列可见 */
  client_failure_count?: number
  protection_rejected_calls?: number
  billing_error_calls?: number
  /** 分母 0 = null(UNTRITRIUM 批4) */
  success_rate: number | null
  cost: number
}

/** 日桶点位:wire 时间键 = `date`(形如 `YYYY-MM-DD`)。
 *
 * 事实源 = 后端手写出口 `rust/interface/api/src/api/reports.rs::point_json`
 * (`json!({ "date": r.bucket, … })`),**不是** Rust 结构体字段名 —— 该结构体的
 * `Serialize` 在响应链上从未被使用(两个 handler 都返回 `Json<Value>`)。
 * PLUMBUM D2(commit `c336c68`)曾误以结构体字段名 `bucket` 为 wire 名,导致
 * 「用量明细」首列恒空 + 活跃度热力图 TypeError;POLONIUM D1 复原真 wire,
 * 并由 `scripts/validation/dto_drift.mjs` 的**手写出口采集面**常驻守。 */
export interface UsageDayPoint extends UsagePointMetrics {
  date: string
}

/** 时桶点位:wire 时间键 = `datetime`(RFC 3339 带偏移,如 `2026-10-16T03:00:00+08:00`)。
 * 同出口在 `granularity === 'hour'` 时把 `date` 改名 `datetime`(`reports.rs` 的
 * `series_payload`),故 hour 轨的镜像字段名必须是 `datetime`。 */
export interface UsageHourPoint extends UsagePointMetrics {
  datetime: string
}

/** 报表点位(day ∪ hour)—— 消费方取桶键一律走 `@/lib/usagePoint` 的
 * {@link import('@/lib/domain/usagePoint').usagePointTime},禁直读字段名(直读即粒度耦合)。 */
export type UsagePoint = UsageDayPoint | UsageHourPoint

/** UNPENTENNIUM D2:`GET /public/repo/stats` 出参(fail-open = stars null → 徽标「—」) */
export interface RepoStatsDto { stars: number | null }

/** GET /v1/usage/daily 响应(APOGEE_V1 D2.3:points 族统一信封;粒度恒 day) */
export interface UsageDaily {
  object: 'list'
  granularity: 'day'
  points: UsageDayPoint[]
  /** 点位**行数**(= points.length),不是 calls/tokens 的度量合计。 */
  total: number
}

/** timeseries 响应(空桶补零)—— **按粒度判别**的联合:day 轨键名 `date`,
 * hour 轨键名 `datetime`。两枚分写而非一枚可选字段,是为了让「拿错了粒度的
 * 键」在类型层就报错,而不是在运行期渲染成空白。 */
export interface UsageSeriesDay {
  object: 'list'
  granularity: 'day'
  points: UsageDayPoint[]
  /** 点位**行数**(= points.length),不是度量合计。 */
  total: number
}

export interface UsageSeriesHour {
  object: 'list'
  granularity: 'hour'
  points: UsageHourPoint[]
  /** 点位**行数**(= points.length),不是度量合计。 */
  total: number
}

/** WO-141 令⑨:group_by=model 的趋势点位(桶 × 模型;Top5+其它聚合在前端)。
 * 时间键恰一枚在场:day 轨 = `date`,hour 轨 = `datetime`(服务端按粒度显式
 * 构造,不做空值占位);`model` 恒非空 —— 空/NULL 归因已由后端归入
 * `__other_models__` 哨兵。 */
export interface UsageModelSeriesPoint {
  date?: string
  datetime?: string
  model: string
  calls: number
  total_tokens: number
}

export interface UsageModelSeries {
  object: 'list'
  granularity: 'day' | 'hour'
  group_by: 'model'
  /** 直出模型键(Token 总量降序;末位可为 `__other_models__` 哨兵,
   * 其余模型与空归因已并入该键)。 */
  models: string[]
  points: UsageModelSeriesPoint[]
  /** 点位**行数**(= buckets × models),不是度量合计。 */
  total: number
}

export type UsageSeries = UsageSeriesDay | UsageSeriesHour

/** 报表区间查询参数(PORTAL_V1 D5) */
export interface UsageRange {
  /** SELENIUM_V1 D6(V178):UTC epoch 秒界(`to` 排他) */
  from?: number
  to?: number
  tz_offset_minutes?: number
  /** DA-04:区间内切换点日程 `epoch:off[,epoch:off]`(缺省 = 恒定偏移 = 旧契约) */
  tz_transitions?: string
}

// ─── PORTAL_V2 §5.4/§5.2.2:批量管理与路由编辑 ──────────────────────────────

export type BatchOp = 'enable' | 'disable' | 'delete'

export interface BatchItemResult {
  id: number | string
  ok: boolean
  error?: string
}

export interface BatchResult {
  results: BatchItemResult[]
  succeeded: number
  failed: number
}

/** PUT /admin/virtual-models/{id}/routes/{routeId} 请求(全可选,PATCH 语义) */
export interface RouteUpdate {
  /** RECTIFY_V3 G-V2a:路由编辑支持换绑上游模型(缺省 = 保留)。
   *  DUBNIUM_V1 D4:目标 = 上游模型专业 ID(`mdl_<uuidv7>`)。 */
  physical_model_uid?: string
  weight?: number
  priority?: number
  is_active?: boolean
}

/**
 * STACK_V1 SD-01:以下三枚原先是 `api/index.ts` 内的本地导出类型 —— 门面拆成
 * 资源模块后它们必须住在契约层(模块间不得相互 import 类型,更不得成环)。
 */
/** 用户侧用量明细筛选(IRIDIUM D1:`tz_offset_minutes` 必声明,缺它则东八区凌晨恒空) */
export interface UsageLogsFilters {
  virtual_model?: string
  /** SELENIUM_V1 D6(V178):UTC epoch 秒界(`to` 排他) */
  from?: number
  to?: number
  tz_offset_minutes?: number
  /** DA-04:同 `UsageRange.tz_transitions` */
  tz_transitions?: string
  /** FERRUM_V1 D8:方向维(缺省 = consumed,与后端一致) */
  direction?: UsageDirection
  page?: number
  page_size?: number
}

/** 创建响应附完整密钥(此后列表行恒直显明文,RHODIUM D6) */
export interface CreatedApiKey extends ApiKeyDto {
  /** 明文本体(TY-03 后只在信封**内层**,不再是响应根键) */
  key: string
}
/** TY-03:`/api/v1/keys` 单实体写信封。创建腿内层多一枚一次性明文 ⇒ 与另两腿分型 */
export interface ApiKeyEnvelope { key: ApiKeyDto }
export interface CreatedKeyEnvelope { key: CreatedApiKey }
/** OSMIUM_V1 D2:`GET /v1/keys/{id}/reveal` 出参(本人域单实体,明文只在此响应内) */
export interface ApiKeyRevealDto { id: number, name: string, key: string, created_at: string }

/** CRAFT_V1 D11:公开配置别名(HORIZON D5 起 DTO 单源,此处仅保既有 import 面) */
export type PublicConfig = PublicConfigDto

/* ════════════════════════════════════════════════════════════════════════════
 * STACK_V1 TY-02：响应**信封**具名层。
 *
 * 旧形态把线上形状直接写在调用点，且同一形状在一个方法里要写两遍（请求泛参与返回
 * 注解各一份）⇒ 契约的第二份副本：后端换一次字段序或加一列，两处可各改一处。
 * 现一律上收本文件：调用点只写名字，形状在此处单源。
 *
 * 命名口径：`*Envelope` = 单实体/单列表的信封(ATLAS D3 的 `{ <entity>: … }` 契约)；
 * `*PageDto` = 分页信封；`*Dto` = 有自身语义的响应载荷(cascade 报告、批量回执等)。
 * ════════════════════════════════════════════════════════════════════════════ */

// ---- 身份域(/auth/*)----
export interface UserEnvelope { user: UserPublic }
/**
 * start/linkStart 出参(UNPENTENNIUM D1):`login_mode` 按提供方分叉 ——
 * `redirect` = 经 authorize_url 整页跳转;`widget`(Telegram)= authorize_url
 * 为 null,携 bot_username + state 由前端装配官方 widget,载荷桥接既有 callback。
 */
export interface OAuthAuthorizeDto {
  authorize_url: string | null
  login_mode?: 'redirect' | 'widget'
  bot_username?: string
  state?: string
}
export interface OAuthIdentitiesEnvelope { identities: OAuthIdentityDto[] }
/** VO-11 互联目录；`unbind_enabled` 缺失 = 未升级后端(前端缺省按 true 处理) */
export interface OAuthDirectoryDto {
  providers: OAuthDirectoryEntry[]
  unbind_enabled?: boolean
}
/** 注册回执(仅 `user` + 是否需验证码；后续 `me` 由 SDK 自己登录拼出) */
export interface RegisterReceiptDto {
  user: MeResponse['user']
  email_verification_required?: boolean
}
export interface RegisterOutcomeDto {
  me: MeResponse | null
  verificationRequired: boolean
}

// ---- 连接 / 上游模型 / 平台模型 ----
export interface ChannelPageDto { channels: ChannelDto[]; total: number; page: number; page_size: number; unassigned_total?: number }
/** RADON_V1 D10:所有权审裁面（channel_owner_assignments）随旧供给模式退役,
 *  `ChannelOwner*Dto` 整族删除 —— 所有权锚 = 平台实例。 */
export interface ChannelDetailEnvelope { channel: ChannelDetailDto }
export interface ChannelEndpointsEnvelope { endpoints: ChannelEndpointDto[] }
export interface ChannelEndpointEnvelope { endpoint: ChannelEndpointDto }
export interface ChannelCredentialsEnvelope { credentials: ChannelCredentialDto[] }
export interface ChannelCredentialEnvelope { credential: ChannelCredentialDto }
/** 双池批量：整批成功 ⇒ 回 list；部分失败 ⇒ 只回 deleted 计数 */
export interface ChannelEndpointBatchDto { endpoints?: ChannelEndpointDto[]; deleted?: number }
export interface ChannelCredentialBatchDto { credentials?: ChannelCredentialDto[]; deleted?: number }
/** 级联报告(渠道/上游模型两型；字段差异是真实契约差异，故不合并) */
export interface AffectedVirtualModelDto { id: number; name: string }
export interface ChannelCascadeDto {
  deleted_physical_models: number
  deleted_routes: number
  affected_virtual_models: AffectedVirtualModelDto[]
}
export interface ChannelDeleteDto { ok: boolean; cascade: ChannelCascadeDto }
export interface PhysicalModelCascadeDto {
  deleted_routes: number
  affected_virtual_models: AffectedVirtualModelDto[]
}
/** 级联预检的「受影响平台模型」面(与删除回执同字段但无 physical_model_id) */
export interface AffectedVirtualModelsDto {
  virtual_models: AffectedVirtualModelDto[]
  deleted_routes: number
}
export interface PhysicalModelDeleteDto { ok: boolean; cascade: PhysicalModelCascadeDto }
export interface PhysicalModelCascadePreviewDto {
  physical_model_id: number
  virtual_models: AffectedVirtualModelDto[]
  deleted_routes: number
}
export interface PhysicalModelPageDto { physical_models: PhysicalModelDto[]; total: number; page: number; page_size: number }
export interface PhysicalModelEnvelope { physical_model: PhysicalModelDto }
export interface PhysicalModelsImportDto { models: PhysicalModelDto[] }
export interface VirtualModelPageDto { virtual_models: VirtualModelDto[]; total: number; page: number; page_size: number; vendors?: VendorOption[] }
/** WO-141 令⑬:厂商筛选选项(全量去重;不受筛选影响,选项稳定) */
export interface VendorOption { key: string, label: string }
export interface VirtualModelEnvelope { virtual_model: VirtualModelDto }
export interface RoutesEnvelope { virtual_model_id: number; routes: RouteDto[] }
/** 创建路由：后端可顺带回自动建的上游模型(PORTAL D9 自定义输入腿；键在信封**内层**) */
export interface RouteWithPhysicalModelDto extends RouteDto { physical_model?: PhysicalModelDto }
/** TY-03:路由写信封的 `route` 由可选改为必填 —— 后端漏包即类型错，不再是运行时静默裸形 */
export interface RouteEnvelope { route: RouteDto }
export interface RouteWithPhysicalModelEnvelope { route: RouteWithPhysicalModelDto }

// ---- 用量 / 钱包 ----
export interface GatewayModelsDto { object: 'list'; data: GatewayModel[] }
// BISMUTH_V1:支付域 DTO(形状只住 types,TY-02)
export type PaymentProviderKind = 'epay' | 'gmpay' | 'wechat' | 'alipay'
export interface PaymentProviderDto {
  id: number
  kind: PaymentProviderKind
  name: string
  currency: string
  /** 通道级收款资产(空 = PSP 自选/占位单;UNHEXTRIUM W5) */
  network: string
  token: string
  topup_min_usd: number
  topup_max_usd: number
}
export interface PaymentProvidersEnvelope { providers: PaymentProviderDto[] }
export type PaymentTopupStatus = 'pending' | 'paid' | 'settled' | 'expired' | 'canceled' | 'failed'
export interface PaymentTopupDto {
  topup_no: string
  purpose: 'topup'
  plan_id: number | null
  cycle: string | null
  amount_usd: number
  /** 通道侧币种(`usd`/`cny`)= 通道属性,入账轴恒为 `amount_usd`(V193) */
  currency: string
  /** 通道侧应收额(人民币单 = 分位归整后的数;前端只呈现,禁再乘率 = V196) */
  provider_amount: number
  /** 建单那一刻冻结的折算率(¥/USD);`null` = USD 通道无率位 */
  fx_rate: number | null
  status: PaymentTopupStatus
  failure_code: string | null
  subscription_id: number | null
  price_drift_usd: number | null
  expires_at: string
  paid_at: string | null
  settled_at: string | null
  /** WO-156:自助取消时刻与操作者(迟到付款仍可入账) */
  canceled_at?: string | null
  canceled_by?: string | null
  /** 收款载体原文(仅 `pending|expired` 两态外显 = 已付单不再给 PSP 地址) */
  checkout_url: string
  /** 载体形态(同上,非 payable 态 = `null`):`qrcode` 站内出码 / `redirect` 整页跳收银台 */
  checkout_kind: 'redirect' | 'qrcode' | null
}
export interface PaymentTopupEnvelope { topup: PaymentTopupDto }
/** WO-156:用户支付单列表行(单状态 + 通道名)。 */
export interface PaymentOrderListItemDto extends PaymentTopupDto {
  provider_id: number
  provider_name: string
}
export interface PaymentOrdersEnvelope {
  orders: PaymentOrderListItemDto[]
  total: number
  page: number
  page_size: number
}
export interface PaymentProviderAdminDto {
  id: number
  kind: PaymentProviderKind
  name: string
  api_base_url: string
  pid: string
  currency: string
  /** 非密文侧参数(`{appid, serial_no}` / `{app_id}`);未设置 = `null`(不伪造空对象) */
  params: Record<string, string> | null
  /** 私钥列是否已有密文(编辑态「留空 = 保留」的呈现判据;编辑表单不回填,明文仅经 E181 reveal 受控回显) */
  has_private_key: boolean
  network: string
  token: string
  notify_allow_cidrs: string
  enabled: boolean
  sort_order: number
  created_at: string
  updated_at: string
}
export interface PaymentProvidersAdminEnvelope { providers: PaymentProviderAdminDto[] }
export interface PaymentProviderEnvelope { provider: PaymentProviderAdminDto }
export interface PaymentOrderDto {
  id: number
  topup_no: string
  user_id: string
  provider_id: number
  purpose: 'topup' | 'plan'
  plan_id: number | null
  cycle: string | null
  amount_usd: number
  /** 通道侧两轴(TELLUR):对账与手工补单核的是 PSP 那侧的数,入账轴恒为 `amount_usd` */
  currency: string
  provider_amount: number
  fx_rate: number | null
  status: PaymentTopupStatus
  provider_trade_no: string | null
  subscription_id: number | null
  failure_code: string | null
  price_drift_usd: number | null
  expires_at: string
  paid_at: string | null
  settled_at: string | null
  created_at: string
}
export interface PaymentOrdersEnvelope { payment_orders: PaymentOrderDto[]; total: number; page: number; page_size: number }
export interface PaymentAttemptDto {
  id: number
  provider_id: number
  topup_no: string | null
  outcome: string
  source_ip: string | null
  digest: string
  excerpt: string | null
  created_at: string
}
export interface PaymentAttemptsEnvelope { attempts: PaymentAttemptDto[]; total: number; page: number; page_size: number }
/** 凭据明文回看单实体轨(V65 同规:明文只坐按需轨,响应恰一顶层键) */
export interface PaymentSecretEnvelope { secret: string; private_key: string | null }
/** 对账 / 手工补单结果:`settled` = 本次是否完成入账,`outcome` = 履约结局标签 */
export interface PaymentSettleEnvelope { settled: boolean; outcome?: string }
/** 通道探测:`probe_code` = PSP 对未知单的业务码(「服务在、单不在」= 通道可用) */
export interface PaymentProbeEnvelope { ok: boolean; probe_code?: number }
export interface WalletBalanceDto { balance: number }
export interface WalletPageDto {
  balance: number
  transactions: WalletTransactionDto[]
  total: number
  page: number
  page_size: number
}
export interface WalletAdjustDto { balance: number; transaction: WalletTransactionDto }
export interface UsageGroupByDto { group_by: string; groups: GroupSummaryDto[] }

// ---- 用户治理 ----
export interface RevokeSessionsDto { ok: boolean; token_version: number }
export interface TokenVersionDto { token_version: number }

// ---- 邮件域 ----
export interface MailTemplateSetsEnvelope { sets: MailTemplateSetDto[] }
export interface MailTemplateSetEnvelope { set: MailTemplateSetDto }
export interface MailThemesEnvelope { themes: string[] }
export interface MailTemplateBindingsEnvelope { bindings: MailTemplateBinding[] }
export interface MailTemplateBindingEnvelope { binding: MailTemplateBinding }
export interface MailThemeContentDto { theme: string; slots: MailThemeSlotDto[] }
export interface MailTemplateTestDto {
  ok: boolean
  via: string
  /** 实际收件地址(留空时 = 装载序首个可用发件箱;吐司必须报出它,V79) */
  recipient: string
}
export interface MailSendersEnvelope { senders: MailSenderDto[] }
/** TY-03:发件邮箱单实体写信封 */
export interface MailSenderEnvelope { sender: MailSenderDto }
export interface SenderSecretDto { password: string }

// ---- 其它治理域 ----
export interface IngressLinesEnvelope { lines: IngressLineDto[] }
export interface IngressLineEnvelope { line: IngressLineDto }
/** CHROMIUM_V1 D5(业主 R4「支持排序」):全量重排的快照契约(与 list 同形) */
export interface IngressLinesOrderEnvelope { lines: IngressLineDto[] }
export interface OAuthProvidersAdminEnvelope { providers: OAuthProviderAdminDto[] }
export interface OAuthProviderAdminEnvelope { provider: OAuthProviderAdminDto }
export interface ClientSecretDto { client_secret: string }
// UNTRISEPTIUM_V1 令③:OAuthBindingsPageDto 随绑定列表页退役
export interface ReservedGroupsEnvelope { groups: ReservedGroupDto[] }
export interface ReservedGroupEnvelope { group: ReservedGroupDto }
export interface ReservedGroupSeedDto { added: number }
export interface ReservedRestoreDto { groups_created: number; names_added: number }
// OPAL_V1 D11:客户端身份白名单信封族(ATLAS_V1 D3 快照契约 `{item}`)
export interface ClientWhitelistEnvelope { items: ClientWhitelistItem[] }
export interface ClientWhitelistItemEnvelope { item: ClientWhitelistItem }
export interface ClientWhitelistRestoreDto { created: number; restored: number }
// YTTERBIUM_V1 D3(业主令③):模型厂商识别规则信封族(对标上方白名单信封;
// wire 契约 = `model_vendor_rules` 表行)
export interface ModelVendorRuleItem {
  id: number
  /** 分类键(`call_logs.model_vendor` 落值;ASCII 小写 slug,UNIQUE NOCASE) */
  name: string
  /** 权威展示名(`shared::modelvendor::display_of` 种子;管理员可改) */
  display_name: string
  /**
   * 锚定匹配模式(wire 契约):
   * `starts:<needle1>[|<needle2>…]` = 归一化串**起点**锚定;
   * `dot:<needle>` = **任一点段**起点锚定(bedrock 虚线 ARN 形态);
   * `,` 分段 = 同键混合锚定(编译期 `anthropic` 键即混合串)。
   */
  match_pattern: string
  /** 分类先匹配序(小者先;种子按编译期 PATTERNS 目录序) */
  priority: number
  is_active: boolean
  /** 行级展示色(null = 呈现层回落派生色) */
  color: string | null
  /** builtin = 内置种子成员(拒删,只能停用;启动幂等 upsert 会重现) */
  builtin: boolean
  created_at: number
}
export interface ModelVendorRulesEnvelope { items: ModelVendorRuleItem[] }
/** BROMINE_V1 D7：厂商规则批量操作出参（部分成功契约与 client-whitelist 同形）。 */
/** MOSCOVIUM_V1 D8(令⑧):逐项诚实契约(不存在/非数字 id = ok:false;与 client-whitelist 同形) */
export interface ModelVendorRulesBatchOpDto {
  items: { id: number, ok: boolean, error?: string }[]
  affected: number
}
export interface ModelVendorRuleItemEnvelope { item: ModelVendorRuleItem }

/** UNQUADUNIUM_V1 令④:邮箱域名识别规则(与厂商规则同形;清单 = 数据) */
export interface EmailDomainRuleItem {
  id: number
  /** 提供商键(slug;图表分段/着色键,UNIQUE NOCASE) */
  name: string
  /** 权威展示名(管理员可改;分布表「归类」列直接用) */
  display_name: string
  /**
   * 匹配模式(wire 契约):`exact:a.com|b.com`(精确)/
   * `suffix:edu.cn`(标签边界后缀)/ `contains:mail.`;`,` 分段可混模式。
   */
  match_pattern: string
  /** 先匹配序(小者先) */
  priority: number
  is_active: boolean
  color: string | null
  /** 内置种子成员(只作展示;一切行等价可删) */
  builtin: boolean
  created_at: number
}
export interface EmailDomainRulesEnvelope { items: EmailDomainRuleItem[] }
export interface EmailDomainRulesBatchOpDto {
  items: { id: number, ok: boolean, error?: string }[]
  affected: number
}
export interface EmailDomainRuleItemEnvelope { item: EmailDomainRuleItem }
/** `POST /admin/email-domain-rules/restore` 出参(补种内置规则数) */
export interface EmailDomainRuleRestoreDto { created: number }
/** 再归因出参(ops 面 `reclassify_model_vendors` 直出 `{updated}`) */
export interface SettingsEnvelope { settings: SystemSettings }
export interface SettingsUpdateDto { settings: SystemSettings; restart_required?: boolean }
// ── T13:归档管理面(状态/阈值/热行数/清单)──
export interface ArchiveTableStatusDto {
  table: string
  settings_key: string
  threshold: number
  hot_rows: number
  deletable: boolean
}
export interface ArchiveStateDto {
  table: string
  watermark_id: number
  watermark_created_at: number
  archived_rows: number
  updated_at: number
}
export interface ArchiveRunDto {
  id: number
  table: string
  file: string
  min_id: number
  max_id: number
  rows: number
  bytes: number
  status: string
  created_at: number
  // T7:管理清单补充字段(status.runs 最近 20 条不带 ⇒ 可选)
  filename?: string
  file_exists?: boolean
  companion_path?: string | null
  companion_exists?: boolean
  checksum?: string | null
  finished_at?: number | null
}
export interface ArchiveStatusDto {
  low_water_pct: number
  batch_rows: number
  call_logs_hot_rows: number
  call_logs_threshold: number
  tables: ArchiveTableStatusDto[]
  states: ArchiveStateDto[]
  runs: ArchiveRunDto[]
}
export interface ArchiveRunNowDto {
  ran_at: number
  results: Array<{
    table: string
    rows?: number
    max_id?: number
    file?: string
    deletable?: boolean
    skipped?: boolean
    error?: string
  }>
}

export interface RestoreDto { status: string; note?: string }
/** 备份下载是**客户端聚合**(blob + 随头文件名)，非后端 JSON 契约 */
export interface BackupFileDto { blob: Blob; filename: string | null }
/** T7:归档文件分页清单 */
export interface ArchiveRunsDto {
  object: string
  data: ArchiveRunDto[]
  total: number
  page: number
  page_size: number
}
export interface ArchiveFileDto { blob: Blob; filename: string | null }
export interface SecretRotationCountsDto {
  channel_credentials: number
  api_keys: number
  mail_senders: number
  oauth_providers: number
}
export interface SecretRotationDto {
  ok: boolean
  rotated: SecretRotationCountsDto
  file_synced: boolean
  note: string
}
/**
 * 已知档位字面量 + 开放位并集(尾项 `| (string & {})`)。
 * 后端声明面(Rust enum / 将来新增的 kind)可前向兼容地送出新值,UI 按未知值回落通用渲染;
 * 而字面量直接并列 `string` 会被其吞掉(整个联合塌成 string ⇒ 零补全、
 * 且 typed lint 判冗余),故名单独取具名 `*Lit`。
 */
export type OAuthFieldKindLit = 'url' | 'text' | 'password' | 'number' | 'boolean' | 'textarea'
export type OAuthProviderKindLit = 'builtin' | 'custom'

/** TECHNETIUM_V1 D1:公开排行榜出参(口径全部服务端直出,V223/V224 前端零自算) */
export type AnalyticsRankDim = 'model' | 'model_vendor' | 'client'
export type AnalyticsGranularity = 'hour' | 'day' | 'week' | 'month'
/** 名次/占比口径(YTTRIUM_V1 D3;分母属服务端,呈现层零自算,V223 扩面;
 *  UNBIHEXIUM_V1 D4/业主令⑤:users = 去重使用人数) */
export type AnalyticsRankMetric = 'calls' | 'tokens' | 'users'
/** 榜行(区间名次;`share` 分母 = 区间口径全量;`key` = 闭集键,厂商维 = lobe 池基名) */
export interface AnalyticsRankRow {
  name: string | null
  key: string | null
  /**
   * OPAL_V1 D9(第四十三次业主后令⑨):模型维呈现投影 = `classify(vm.name)`
   * (榜色按厂商,柱色同吃这枚键);厂商/客户端维无此键(缺省 = null)。
   */
  vendor_key?: string | null
  /**
   * WO-150 T4(业主令①):客户端/厂商维行级图标键 = 识别注册表对**事实键**
   * (UA 原串 / vendor_model_id)实时匹配出的规则 slug(名称是壳,图标同律);
   * 未命中/哨兵行 = null,呈现层不渲染图标。模型维无此键(走 vendor_key)。
   */
  icon_key?: string | null
  /**
   * OPAL_V1 D11(第四十三次业主后令⑪):客户端维行级展示色 = 白名单注册表
   * `color`(管理可改,写后热重建即生效);未登记/哨兵行缺省 = null,呈现层
   * 回落 `deriveColorOf` 派生色 / 中性 `--muted`。模型/厂商维无此键。
   */
  color?: string | null
  calls: number
  total_tokens: number
  /** UNBIHEXIUM_V1 D4(业主令⑤):去重使用人数(metric=users 榜的名次值;其余口径缺省) */
  users?: number
  share: number
}
/** 桶段(`bucket_share` 分母 = 该桶全量;Σ段+rest ≡ 1.0 当桶有调用) */
export interface AnalyticsBucketSegment {
  name: string | null
  key: string | null
  calls: number
  total_tokens: number
  /** UNBIHEXIUM_V1 D4:该桶该组去重使用人数(metric=users 榜) */
  users?: number
  bucket_share: number
}
export interface AnalyticsBucket {
  /** 桶标签(hour = `MM-DD HH:00`;day/week = `YYYY-MM-DD`;month = `YYYY-MM`) */
  label: string
  /**
   * OPAL_V1 D10(第四十三次业主后令⑩):零量桶标记 —— 桶空 ⇔ 该桶**调用数为 0**
   * (与口径 metric 正交;tokens=0 但有调用 ≠ 空)。服务端直出(口径属事实不属
   * 呈现,V223);份额维据此画中性满高轨 + 「无调用」提示。
   */
  empty: boolean
  total_calls: number
  total_tokens: number
  /** UNBIHEXIUM_V1 D4:该桶去重使用人数(metric=users 榜) */
  total_users?: number
  segments: AnalyticsBucketSegment[]
  rest: { calls: number, total_tokens: number, users?: number, bucket_share: number }
}
export interface AnalyticsRankBoard {
  dim: AnalyticsRankDim
  /** 区间**全量**(XENON_V1 D3/V252:服务端直出,呈现层零求和 —— 榜头总 Token 用) */
  total_calls: number
  total_tokens: number
  /** UNBIHEXIUM_V1 D4:区间去重使用人数合计(metric=users 榜) */
  total_users?: number
  rank: AnalyticsRankRow[]
  rest: { calls: number, total_tokens: number, users?: number, share: number }
  buckets: AnalyticsBucket[]
}
export interface AnalyticsRankings {
  object: 'list'
  granularity: AnalyticsGranularity
  /** 名次/占比口径 = 请求 `metric` 回显(YTTRIUM_V1 D3;缺省 calls) */
  rank_by: AnalyticsRankMetric
  top: number
  boards: AnalyticsRankBoard[]
}

/** ZIRCONIUM_V1 D9:`/api/v1/public/config.ingress_lines` 行(origin + 可选展示名) */
export interface PublicIngressLine {
  origin: string
  name?: string | null
}

// ─── FERRUM_V1 D7:提现域(commerce 2077;人工打款 MVP)───────────────────

export type WithdrawalStatus = 'requested' | 'paid' | 'rejected'

/** 用户面提现单(金额 USD 十进制;时间 = UTC epoch 秒)。 */
export interface WithdrawalDto {
  id: number
  withdrawal_no: string
  amount: number
  currency: 'usd' | 'cny'
  status: WithdrawalStatus
  psp_ref: string | null
  failure_reason: string | null
  requested_at: number
  decided_at: number | null
}

/** 管理面提现单:在用户面形状上追加归属与裁决人(处理队列行). */
export interface AdminWithdrawalDto extends WithdrawalDto {
  user_id: string
  username: string | null
  decided_by: string | null
}

export interface WithdrawalEnvelope { withdrawal: WithdrawalDto }
export interface WithdrawalsPageDto {
  withdrawals: WithdrawalDto[]
  total: number
  page: number
  page_size: number
}
export interface AdminWithdrawalEnvelope { withdrawal: AdminWithdrawalDto }
export interface AdminWithdrawalsPageDto {
  withdrawals: AdminWithdrawalDto[]
  total: number
  page: number
  page_size: number
}

/** UNTRINILIUM_V1 D3(令⑤)建;UNTRITRIUM 批2 Q2 改名:交易流水行(管理面;username 服务端批查补齐)。
 * 金额/余额 = USD 十进制带符号(与服务端 `micros_to_usd` 出参同形)。 */
export interface AdminWalletTransaction {
  id: number
  user_id: string
  username: string | null
  kind: WalletTransactionDto['kind']
  amount: number
  balance_after: number
  ref_id: string | null
  memo: string
  created_at: number
}

export interface AdminWalletTransactionsEnvelope {
  transactions: AdminWalletTransaction[]
  total: number
  page: number
  page_size: number
}

// ─── RADON_V1(第八十五次业主令):平台实例 / 实例模型 / 用户凭证 ───────────────

/** COPERNICIUM_V1 S02(G1-T1,令⑥):驱动标签闭集 —— 词面与后端
 *  `DriverTag` serde snake_case 同源(rust/drivers/trait/src/lib.rs `as_str`);
 *  多标签合法,呈现元数据禁影响行为(令⑦)。 */
export type DriverTag = 'open' | 'private' | 'anonymous' | 'public_welfare'

/** 驱动类型三值闭集:openapi(标准开放协议)/web(网页反向)/agent(特定客户端);呈现/分域元数据,禁影响行为。 */
export type DriverType = 'openapi' | 'web' | 'agent'

export interface ProviderDriver {
  name: string
  display_name: string
  description?: string
  /** WO-126 令④⑤:类型标记闭集(openapi/web/agent)。 */
  driver_type?: DriverType
  /** COPERNICIUM_V1 S02(G1-T1,令⑥):标签闭集(非空,后端编译器强制逐家声明)。 */
  tags?: DriverTag[]
  /** COPERNICIUM_V1 S02(G1-T2,令⑰)→ UNBIQUADIUM D5(WO-122 令④)改判两源:
   *  官网 = 驱动内置默认(如 Base URL);实例级自定义走 config.website,
   *  生效值随实例 DTO `website` 下发(管理端覆写注册表已退役)。 */
  website?: string | null
  protocols: ProtocolName[]
  credential_acquisition: string[]
  account_kinds: string[]
  form_schema: DriverFormField[]
  /**
   * PROTACTINIUM_V1 D1(令①):凭证字段声明 —— 由每一个具体用户提交的身份材料
   * (如 provider-specific `account_id`),随凭证行走、按用户隔离;与 `form_schema`
   * (平台配置面)三面分治。答案随凭证提交 `fields` 收敛。
   */
  credential_schema: DriverFormField[]
  /** RADIUM_V1 D5：驱动自带五语资源原文（未注册 = null ⇒ 回落 manifest 原文）。 */
  i18n?: string | null
  icon_key?: string | null
  default_base_url?: string | null
  catalog_source?: string
  accepts_paste_credentials?: boolean
  /** FERMIUM_V1 D7(令⑧):提交类型声明(结构化;与上行 serde wire 名数组并行 ——
   *  逐项 kind + 手贴/铸造位;管理端类型感知创建面单源) */
  credential_acquisition_detail?: Array<{ kind: string, paste: boolean, minted: boolean }>
  oauth?: { id: string; display_name: string; flows: string[]; sms_password_required?: boolean } | null
  capabilities?: { list_models?: boolean; query_balance?: boolean; claim_quota?: boolean }
  /** UNTRIOCTIUM T1(WO-136 令⑦):UA 策略支持集(四值闭集子集;派生单点 =
   *  DriverManifest::supported_ua_strategies,非标准类型恒 [built_in])。 */
  supported_ua_strategies?: Array<'built_in' | 'passthrough' | 'gateway_default' | 'custom'>
  /** 2026-12-12 业主令③:驱动缺省 UA 档(openapi = gateway_default,
   *  Locked = built_in)。新建实例初值只吃本字段,禁止用支持集首项猜。 */
  default_ua_strategy?: 'built_in' | 'passthrough' | 'gateway_default' | 'custom'
  /** WO-156:该驱动能否关闭证书校验(自管 TLS 的驱动 = false)。 */
  tls_verify_supported?: boolean
  /**
   * ACTINIUM_V1 D2:实例**默认参数集**（文本 / 开关 / 勾选全部来自驱动声明）。
   * 新建界面的全部初值只吃本字段 —— 前端零 `is_active: true` / `[...d.protocols]`
   * 这类策略字面量（第八十八次业主令⑤「内置不是硬编码」）。
   */
  defaults?: DriverDefaults
}

/** 驱动声明派生的一条默认接入点（声明序 = 优先级序）。 */
export interface DriverDefaultEndpoint {
  url: string
  protocols: ProtocolName[]
  enabled: boolean
  /** 首选行（声明派生：适用集内首个启用行） */
  preferred: boolean
  account_kind?: string | null
}

/** 驱动声明派生的实例默认参数集（与 `rust/drivers/trait::DriverDefaults` 同构）。 */
export interface DriverDefaults {
  display_name: string
  enabled: boolean
  protocols: ProtocolName[]
  endpoints: DriverDefaultEndpoint[]
}

/** 驱动声明表单字段（与 `rust/drivers/trait::FieldSpec` 同构；声明序 = 展示序）。 */
export interface DriverFormField {
  key: string
  label: string
  kind: 'text' | 'password' | 'number' | 'switch' | 'select' | 'multi_select'
  required: boolean
  default?: string | null
  /** `(value, label)` 二元组；JSON 里是二维数组。 */
  options?: ReadonlyArray<readonly [string, string]>
  placeholder?: string | null
  help?: string | null
  section?: string | null
  one_of_group?: string | null
}

/** 单网关进程的推理容量快照;计数不是上游配额。 */
export interface ProviderCapacityStatus {
  max_concurrency: number
  max_concurrency_per_credential: number
  credential_cooldown_secs: number
  inflight: number
  credential_inflight: number
  cooldown_until: number | null
  observed_at: number
}

export interface ProviderInstance {
  /** DUBNIUM_V1 D4(令④):`id` = 专业 ID(`pi_<uuidv7>`;旧自增 int 退役)。 */
  id: string
  slug: string
  display_name: string
  driver_name: string
  /** 首个启用接入点的派生快照（ACTINIUM_V1 D3；写面不收该字段）。 */
  base_url: string
  /** UNBIQUADIUM D5(WO-122 令④):生效官网(实例 config.website > 驱动内置;后端解析单源)。 */
  website?: string | null
  protocols: ProtocolName[]
  config: Record<string, unknown>
  capacity?: ProviderCapacityStatus
  is_active: boolean
  /** AMERICIUM_V1 D8:实例是否接收新凭证(缺省 true;与实例整停/单凭证停用三语义分离)。 */
  is_public?: boolean
  /** WO-156:上游 TLS 证书校验(缺省 true;自管 TLS 驱动恒 true)。 */
  tls_verify?: boolean
  /** WO-156:UA 策略四值闭集(缺省 built_in)。 */
  user_agent_strategy?: 'built_in' | 'passthrough' | 'gateway_default' | 'custom'
  /** WO-156:custom 策略值。 */
  user_agent?: string
  /** ACTINIUM_V1 D3:接入点池（序 = 优先级序）。 */
  endpoints?: ProviderEndpoint[]
  model_count?: number
  credential_count?: number
  icon_key?: string | null
  created_at?: string
  updated_at?: string
}

/**
 * 用户面实例行(UNBIHEXIUM_V1 D5/业主令⑥:手写出口 `user_instance_view` 的
 * **专属镜像** —— ACTINIUM_V1 D9 边界:只出选择器字段,平台 `config`/接入点
 * 地址/执行腿 id 不下发给普通用户;旧形态与管理面共用 `ProviderInstance`
 * 合并接口,dto_drift 出口对账据此揪出六枚「用户面才下发」字段的错挂)。
 */
export interface ProviderInstanceUserView {
  id: string
  slug: string
  display_name: string
  driver_name: string
  icon_key?: string | null
  capacity?: ProviderCapacityStatus
  protocols: ProtocolName[]
  is_active: boolean
  is_public?: boolean
  /** UNBIQUADIUM D5(令④):生效官网随实例下发(用户面一键跳官网创建凭证)。 */
  website?: string | null
  accepts_paste_credentials?: boolean
  /** FERMIUM_V1 D7(令⑧):提交类型声明(逐项 kind + 手贴/铸造位;呈现面单源)。
   *  UNBIHEXIUM_V1 D5(业主令⑥):wire 键 = `credential_acquisition_detail`
   *  (与驱动 manifest 的 `credential_acquisition: string[]` 异形分义)。 */
  credential_acquisition_detail?: Array<{ kind: string, paste: boolean, minted: boolean }>
  /** PROTACTINIUM_V1 D1:凭证字段声明(用户面实例 DTO 内联;提交面渲染所需)。 */
  credential_schema?: DriverFormField[]
  /** 驱动自带五语资源原文(凭证表单文案;未注册 = null)。 */
  driver_i18n?: string | null
  oauth?: { id: string; flows: string[]; sms_password_required?: boolean } | null
  credential_count?: number
  my_credential_count?: number
}

/**
 * 提供商接入点（多 BaseURL 池的一行；ACTINIUM_V1 D3/D4）。
 * `built_in` = 驱动声明种入行（不可改址、不可删；锁定驱动）。
 */
export interface ProviderEndpoint {
  id: number
  base_url: string
  priority: number
  is_active: boolean
  protocols: ProtocolName[]
  built_in: boolean
}

/** 接入点提交项（整表替换；序 = 优先级序）。 */
export interface ProviderEndpointInput {
  base_url: string
  protocols?: string[]
  is_active?: boolean
}

/**
 * 用户面提供商（ACTINIUM_V1 D9：第八十八次业主令⑥边界）——
 * **只出选择器字段**：平台 `config` 与接入点地址不再下发给普通用户。
 */
export interface UserProviderInstance {
  id: number
  slug: string
  display_name: string
  driver_name: string
  protocols: ProtocolName[]
  is_active: boolean
  is_public?: boolean
  accepts_paste_credentials?: boolean
  oauth?: { id: string; flows: string[]; sms_password_required?: boolean } | null
  /** UNBIQUADIUM D5:生效官网(用户凭证提交面一键跳转数据源)。 */
  website?: string | null
  credential_count?: number
  my_credential_count?: number
  icon_key?: string | null
}

/** BERKELIUM_V1 D10(令⑩):目录预览响应(不落库 + 已添加锚集)。
 *  FERMIUM_V1 D2/D3(令②③④):`source = live | snapshot` —— snapshot = 驱动
 *  内置快照(降级 `degraded=true` 且 `error` 携原始稳定码;或无目录端点驱动的
 *  权威源 `degraded=false`)。快照数据禁参与清理差集(前端禁用清理入口)。 */
export interface ProviderCatalogPreviewDto {
  models: UpstreamCatalogModel[]
  existing: string[]
  source?: 'live' | 'snapshot'
  degraded?: boolean
  error?: { code?: string | null, message?: string } | null
}

/** BERKELIUM_V1 D10(令⑩):勾选添加结果(created / 已存在跳过 / 上游未知跳过)。 */
export interface CatalogBindResultDto {
  created: number
  skipped_existing: number
  skipped_unknown: number
  source?: 'live' | 'snapshot'
  degraded?: boolean
}

/** 业主令 2026-12-11 第二批：清理差集结果（stale 全删，含被映射引用者）。 */
export interface CatalogCleanupResultDto {
  stale: string[]
  deleted: number
  applied: boolean
}

/**
 * BERKELIUM_V1 D10(第九十四次业主令⑩):上游目录预览行(驱动 `list_models` 出参)。
 * 任一可选字段缺省 = 上游未声明(诚实性纪律:宁缺毋造)。
 */
export interface UpstreamCatalogModel {
  name: string
  display_name?: string | null
  context_window?: number | null
  max_output_tokens?: number | null
  price_input_per_1m_usd?: number | null
  price_output_per_1m_usd?: number | null
}

export interface ProviderInstanceModel {
  /** DUBNIUM_V1 D4(令④):`id` = 专业 ID(`mdl_<uuidv7>`)。 */
  id: string
  instance_id: string
  instance_slug?: string
  instance_display_name?: string
  driver_name?: string
  /** COPERNICIUM_V1 S03(G10-T1,令⑭/V248):实例驱动图标键随行自带(V52 行数据自证) */
  instance_icon_key?: string | null
  vendor_model_id: string
  /** NOBELIUM_V1 D4:模型图标归因(服务端派生,与平台模型同源分类器) */
  model_vendor?: string
  model_vendor_name?: string
  /** NOBELIUM_V1 D3:上游模型零参数 —— 展示名/上下文/最大输出/三价全部退役 */
  is_active: boolean
  referenced_by: number
  /** TELLURIUM_V1:上游模型健康(缺省 = 从未失败,active)。 */
  health?: EntityHealthDto
}

/** 凭证/上游模型三态健康(TELLURIUM_V1;只读派生)。 */
export interface EntityHealthDto {
  state: 'active' | 'cooling' | 'open' | 'retired'
  reason: string
  cooldown_until: number | null
  failure_streak: number
  cooldown_count: number
  /** 连续熔断次数(达到策略上限即退役)。 */
  open_count?: number
  last_success_at: number | null
}

export interface ProviderCredential {
  /** DUBNIUM_V1 D4(令④):`id` = 专业 ID(`crd_<uuidv7>`)。 */
  id: string
  /** DUBNIUM_V1 D4:所属实例引用 = 专业 ID(`pi_<uuidv7>`)。 */
  instance_id: string
  instance_slug: string
  instance_display_name: string
  driver_name: string
  /** UNTRIOCTIUM T12:管理面余额腿寻址键(渠道 int id)。 */
  channel_id: number
  channel_credential_id: number
  submitter_user_id: string
  submitter_username: string
  label: string
  auth_method: string
  /** UNQUADPENTIUM_V1 令③:可见性(private = 仅权利人可被撮合 / public = 平台开放)。 */
  visibility?: 'private' | 'public'
  account_key?: string | null
  is_active: boolean
  capacity?: ProviderCapacityStatus
  /** TELLURIUM_V1:凭证健康(缺省 = 从未失败,active)。 */
  health?: EntityHealthDto
  validated_at?: number | null
  key_hint: string
  kind: string
  oauth_provider_id?: string | null
  expires_at?: number | null
  created_at?: string
  updated_at?: string
}

/** LAWRENCIUM_V1 D8(令⑪):铸币待批单行(双人复核队列)。 */
export interface MintRequestDto {
  id: number
  kind: string
  target_user_id: string
  amount: number
  memo: string
  status: 'pending' | 'approved' | 'rejected'
  requested_by: string
  decided_by?: string | null
  decided_at?: number | null
  created_at: number
}

export interface MintRequestEnvelope { mint_request: MintRequestDto }
export interface MintRequestsEnvelope {
  mint_requests: MintRequestDto[]
  total: number
  page: number
  page_size: number
}

export interface CredentialMetrics {
  calls: number
  success_count: number
  error_count: number
  /** 分母 0 = null(UNTRITRIUM 批4) */
  success_rate: number | null
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
  cached_tokens: number
  cost_micros: number
  ttft_p50_ms: number | null
  ttft_p95_ms: number | null
  latency_p50_ms: number | null
  latency_p95_ms: number | null
  last_used_at: number | null
  last_error_code: string | null
}

export interface ProviderDriversEnvelope {
  drivers: ProviderDriver[]
  total: number
  /** T9:DB 中已有实例引用、但本二进制未链接的驱动名(部署/改名诊断)。 */
  unlinked_drivers?: string[]
}
export interface ProviderInstancesEnvelope { provider_instances: ProviderInstance[]; total: number }
export interface ProviderEndpointsEnvelope {
  /** DUBNIUM_V1 D4:实例引用 = 专业 ID。 */
  provider_instance_id: string
  endpoints: ProviderEndpoint[]
}
export interface ProviderInstanceEnvelope { provider_instance: ProviderInstance }
/** FERMIUM_V1 D5(令⑥):平台模型同档 —— 服务端分页(q 模糊 + page/page_size 回显)。 */
export interface ProviderInstanceModelsEnvelope {
  instance_models: ProviderInstanceModel[]
  total: number
  page: number
  page_size: number
}

/** CALIFORNIUM_V1 D2(CF-05):批量启停/删除结果(TY-02:SDK 调用点禁内联形状)。
 *  业主令 2026-12-11 第二批：末腿守卫与引用跳过均退役，set_active 全量生效，
 *  delete 级联删路由腿。 */
export interface InstanceModelBatchResult {
  updated?: number
  requested: number
  deleted?: number
  routes_removed?: number
}

/** FERMIUM_V1 D5(令⑥ / Q-7 A):上游模型被引用清单(行菜单「查看引用」)。 */
/** FERMIUM_V1 D6(令⑦):用户凭证批量结果(set-based 单事务;所有权谓词随语句) */
export interface MyCredentialBatchResult {
  action: 'enable' | 'disable' | 'delete'
  updated?: number
  deleted?: number
  requested: number
  skipped_not_owned: number
  /** TELLURIUM_V1:批量启用时真实校验失败、保持停用的条数。 */
  validation_failed?: number
}
export interface InstanceModelReferencesEnvelope {
  references: Array<{ virtual_model_id: number, virtual_model_name: string }>
}

/** CALIFORNIUM_V1 D2(CF-06):admin 凭证编辑出参(TY-02 同律)。 */
export interface AdminCredentialUpdateResult {
  provider_credential: {
    id: string
    label: string
    is_active: boolean
    validated_at: number | null
    updated_at: number
  }
}
export interface ProviderInstanceModelEnvelope { instance_model: ProviderInstanceModel }
export interface ProviderCredentialsEnvelope { provider_credentials: ProviderCredential[]; total: number }
export interface ProviderCredentialEnvelope { provider_credential: ProviderCredential }
export interface ProviderCredentialSecretEnvelope { provider_credential: { id: string; secret: string; key_hint: string } }
export interface CredentialMetricsEnvelope { credential_id?: string; metrics: CredentialMetrics }
export interface ProviderOAuthDto { id: string; display_name: string; flows: string[]; sms_password_required?: boolean }
export interface ProviderOAuthProvidersEnvelope { providers: ProviderOAuthDto[] }
export interface CredentialValidateEnvelope { valid: boolean; validated_at?: number }

export interface OAuthFlowEnvelope { kind?: string; flow_id?: string; status?: string; url?: string; verification_url?: string; user_code?: string; qr_content?: string; phone_hint?: string; expires_at?: number; interval?: number; poll_credential?: unknown }

/** 令②(第一百一十九次):公告条目(用户面带 `read`;管理面带 `status`)。 */
export interface AnnouncementDto {
  id: string
  title: string
  body: string
  category: 'notice' | 'maintenance' | 'feature' | 'security'
  level: 'normal' | 'important' | 'critical'
  presentation: 'center' | 'popup'
  version: number
  published_at?: string | null
  expires_at?: string | null
  created_at?: string
  updated_at?: string
  /** 用户面:当前用户是否已读(按当前版本) */
  read?: boolean
  /** 管理面:草稿/已发布/已撤回 */
  status?: 'draft' | 'published' | 'withdrawn'
}

export interface AnnouncementsEnvelope {
  object: 'list'
  data: AnnouncementDto[]
  /** 用户面:未读数(登录用户口径) */
  unread_count?: number
  /** 统计口径声明 */
  counted?: 'authenticated_users'
}

export interface AnnouncementEnvelope {
  announcement: AnnouncementDto
}

export interface AnnouncementReadAllDto {
  marked: number
}

export interface AnnouncementStatsDto {
  audience_total: number
  viewed_users: number
  read_users: number
  version: number
}

export interface AnnouncementUpsertBody {
  title: string
  body: string
  category?: AnnouncementDto['category']
  level?: AnnouncementDto['level']
  presentation?: AnnouncementDto['presentation']
  expires_at?: number | null
}

// ─── Promotion domain (2026-12-13): gifts / tasks / activities / gift codes ──

/** Condition-driver field declared by the backend manifest. */
export interface MarketingFieldDto {
  key: string
  label_key: string
  input: 'text' | 'integer' | 'select' | 'multi_select' | 'boolean'
  options: string | null
  values: string[] | null
  required: boolean
  numeric: boolean
  min: number | null
  max: number | null
  default_int: number | null
  default_bool: boolean | null
}

/** Task condition-driver list. */
export interface MarketingDriverManifestDto {
  kind: string
  label_key: string
  fields: MarketingFieldDto[]
}

export interface MarketingDriverListDto {
  object: 'list'
  data: MarketingDriverManifestDto[]
  total: number
}

/** Stored condition (one driver + params). */
export interface RewardConditionWriteDto {
  driver: string
  params: Record<string, unknown>
}

export interface RewardProgressDto {
  current: number
  target: number | null
  known: boolean
}

/** Structurally shared by admin tasks and user task progress rows. */
export interface RewardConditionDto {
  id: number
  code: string
  title: string
  description: string
  kind: string
  params: Record<string, unknown>
  labels?: Record<string, string>
  action?: string | null
  progress: RewardProgressDto
  passed: boolean
  blocked?: boolean
  verification_required?: boolean
  error?: string | null
}

/** 422 claim rejection row (top-level `failed_tasks`). */
export interface RewardFailedTaskDto {
  id: number
  code: string
  title: string
  description?: string
  kind: string
  params: Record<string, unknown>
  progress: RewardProgressDto
  known: boolean
  passed?: boolean
}

export interface RewardModelRefDto {
  id: number
  name: string
}

export type GiftKind = 'balance' | 'tokens' | 'subscription'

/** Gift (a deliverable attached to one or more activities / code batches). */
export interface GiftDto {
  id: number
  code: string
  kind: GiftKind
  title: string
  description: string
  amount_micros: number | null
  tokens: number | null
  plan_code: string | null
  valid_days: number
  is_enabled: boolean
  models: RewardModelRefDto[]
  created_at: string
  updated_at: string
}

export interface GiftWriteBody {
  kind: GiftKind
  title: string
  description: string
  amount_micros?: number | null
  tokens?: number | null
  valid_days: number
  is_enabled: boolean
  model_ids: number[]
}

export interface GiftPageDto {
  object: 'list'
  data: GiftDto[]
  total: number
  page: number
  page_size: number
}

/** Admin task. */
export interface MarketingTaskDto {
  id: number
  code: string
  kind: string
  params: Record<string, unknown>
  title: string
  description: string
  is_enabled: boolean
  created_at: string
  updated_at: string
}

export interface MarketingTaskWriteBody {
  kind: string
  params: Record<string, unknown>
  title: string
  description: string
  is_enabled: boolean
}

export interface MarketingTaskPageDto {
  object: 'list'
  data: MarketingTaskDto[]
  total: number
  page: number
  page_size: number
}

/** User activity = N gifts + N tasks + limits/window. */
export interface RewardActivityDto {
  id: number
  code: string
  title: string
  description: string
  /** First gift (compatibility field); prefer `gifts`. */
  gift: GiftDto | null
  gift_id?: number | null
  gift_ids: number[]
  gifts: GiftDto[]
  gift_models: number[] | null
  starts_at: string | null
  ends_at: string | null
  popup: boolean
  claimed: boolean
  claimable: boolean
  verification_required: boolean
  daily_limit: number | null
  claimed_today: number
  daily_remaining: number | null
  per_user_limit: number | null
  per_user_claimed: number
  per_user_remaining: number | null
  total_limit: number | null
  claimed_total: number
  total_remaining: number | null
  claim_period: 'once' | 'daily'
  next_reset_at: string
  tasks: RewardConditionDto[]
  progress: RewardProgressDto
}

export interface RewardActivityListDto {
  object: 'list'
  data: RewardActivityDto[]
  total: number
}

/** Admin activity. */
export interface MarketingActivityAdminDto {
  id: number
  code: string
  title: string
  description: string
  /** First gift (compatibility field); prefer `gifts`. */
  gift_id: number | null
  gift_ids: number[]
  gift: GiftDto | null
  gifts: GiftDto[]
  task_ids: number[]
  starts_at: string | null
  ends_at: string | null
  daily_limit: number | null
  per_user_limit: number | null
  total_limit: number | null
  popup: boolean
  is_enabled: boolean
  claimed_delivery: number
  created_at: string
  updated_at: string
}

export interface MarketingActivityWriteBody {
  title: string
  description: string
  gift_ids: number[]
  /** Legacy single-gift alias; ignored when `gift_ids` is present. */
  gift_id?: number
  task_ids: number[]
  starts_at: number | null
  ends_at: number | null
  daily_limit: number | null
  per_user_limit: number | null
  total_limit: number | null
  popup: boolean
  is_enabled: boolean
}

export interface MarketingActivityPageDto {
  object: 'list'
  data: MarketingActivityAdminDto[]
  total: number
  page: number
  page_size: number
}

/** One gift delivery inside a claim/redeem response. */
export interface RewardDeliveryDto {
  gift: GiftDto
  cards: QuotaCardDto[]
  balance_micros: number | null
}

/** Claim receipt: balance credits and/or quota-card issuances. */
export interface RewardActivityClaimDto {
  claim: {
    claim_uid: string
    activity_id: number
    claimed_at: string
  }
  /** First gift (compatibility field); prefer `gifts`. */
  gift: GiftDto
  gifts: GiftDto[]
  deliveries: RewardDeliveryDto[]
  cards: QuotaCardDto[]
  balance_micros: number | null
}

export interface RewardCodeRedeemResultDto {
  gift: GiftDto
  gifts: GiftDto[]
  deliveries: RewardDeliveryDto[]
  cards: QuotaCardDto[]
  balance_micros: number | null
}

/** Gift issue (activity claim or code redemption) as seen by its owner. */
export interface RewardIssueDto {
  id: number
  gift_id: number
  gift_title: string | null
  gift_code: string | null
  source: 'activity' | 'code'
  status: string
  issued_ref: string | null
  created_at: string
  issued_at: string | null
}

export interface RewardIssuePageDto {
  object: 'list'
  data: RewardIssueDto[]
  total: number
  page: number
  page_size: number
}

/** Gift-code batch list row. */
export interface GiftCodeBatchDto {
  id: number
  batch_uid: string
  /** First gift (compatibility field); prefer `gifts`. */
  gift_id: number | null
  gift_ids: number[]
  gift: GiftDto | null
  gifts: GiftDto[]
  title: string
  memo: string
  quantity: number
  redeemed: number
  expires_at: string | null
  is_active: boolean
  created_at: string
}

export interface GiftCodeBatchPageDto {
  object: 'list'
  data: GiftCodeBatchDto[]
  total: number
  page: number
  page_size: number
}

export interface GiftCodeBatchCreateBody {
  gift_ids: number[]
  /** Legacy single-gift alias; ignored when `gift_ids` is present. */
  gift_id?: number
  title: string
  memo: string
  quantity: number
  expires_at: number | null
}

/** Plaintext codes are present only in the create response. */
export interface GiftCodeBatchCreateDto {
  id: number
  codes: string[]
}

export interface GiftCodeItemDto {
  id: number
  code_hint: string
  max_uses: number
  redeemed: number
  expires_at: string | null
  is_active: boolean
  created_at: string
}

export interface GiftCodeItemPageDto {
  object: 'list'
  data: GiftCodeItemDto[]
  total: number
  page: number
  page_size: number
}

export interface GiftCodeRevealDto {
  code: string
  hint: string
}

export interface GiftCodeClaimDto {
  id: number
  user_id: string
  username: string | null
  redeemed_at: string
}

export interface GiftCodeClaimPageDto {
  object: 'list'
  data: GiftCodeClaimDto[]
  total: number
  page: number
  page_size: number
}

export interface MarketingClaimDto {
  id: number
  claim_uid: string
  user_id: string
  username: string | null
  activity_id: number
  evidence: Record<string, unknown> | null
  claimed_at: string
}

export interface MarketingClaimPageDto {
  object: 'list'
  data: MarketingClaimDto[]
  total: number
  page: number
  page_size: number
}

export interface RewardBatchItemDto {
  id: string
  ok: boolean
  error?: string
}

export interface RewardBatchResultDto {
  results: RewardBatchItemDto[]
  succeeded: number
  failed: number
}

/** Quota card status (derived; no state column). */
export type QuotaCardStatus = 'active' | 'exhausted' | 'expired' | 'revoked'

/** User quota card (list/detail share the same projection). */
export interface QuotaCardDto {
  id: number
  card_uid: string
  user_id?: string
  username?: string | null
  title: string
  tokens_total: number
  tokens_used: number
  tokens_remaining: number
  valid_from: string
  expires_at: string | null
  status: QuotaCardStatus
  models: RewardModelRefDto[]
}

export interface QuotaCardPageDto {
  object: 'list'
  data: QuotaCardDto[]
  total: number
  page: number
  page_size: number
}

export interface RewardCardUsageDto {
  request_id: string
  virtual_model_id: number
  tokens: number
  covered_micros: number
  created_at: string
}

export interface RewardCardDetailDto {
  card: QuotaCardDto
  usage: RewardCardUsageDto[]
  usage_total: number
}

export interface RewardModelOptionDto {
  id: number
  name: string
}

export interface RewardModelOptionListDto {
  data: RewardModelOptionDto[]
}

export interface RewardBindingTokenDto {
  provider: string
  token: string
}
