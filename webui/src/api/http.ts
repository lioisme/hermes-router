import axios, { type AxiosError, type AxiosResponse } from 'axios'
import { ref } from 'vue'
import { bcp47Of, hasMsg, lang, t, type MessageKey } from '@/locales'
import { recordFailure } from '@/lib/diagnostics'
import { STORAGE_KEYS, getFromEither, putIntoRemembered, removeFromBoth } from '@/lib/storage'

const ACCESS_KEY = STORAGE_KEYS.access
const REFRESH_PERSIST_KEY = STORAGE_KEYS.refresh
const REFRESH_SESSION_KEY = STORAGE_KEYS.refreshSession

// STACK_V1 HS-08:三个私有包装搬到 `lib/storage.ts`(唯一触碰位 + 唯一异常策略)。
// 留这三个别名是为了让下面的 20 个调用点零扰动 —— 语义与旧形态逐字同形。
const readStored = getFromEither
const writeStored = (key: string, value: string, remember = true) => putIntoRemembered(key, value, remember)
const clearStored = removeFromBoth

/** access token 单一事实源（响应式） */
export const accessToken = ref<string | null>(readStored(ACCESS_KEY))

export function loadRefreshToken(): string | null {
  return readStored(REFRESH_PERSIST_KEY) ?? readStored(REFRESH_SESSION_KEY)
}

/** refresh 是否在持久存储（"记住我"语义；session.ts 存储归属判定用） */
export function hasPersistentRefresh(): boolean {
  return readStored(REFRESH_PERSIST_KEY) != null
}

export function storeTokens(access: string, refresh: string, remember: boolean) {
  accessToken.value = access
  // access 始终落 localStorage；refresh 按“记住我”决定归属（写Stored 会清理另一侧）
  writeStored(ACCESS_KEY, access, true)
  writeStored(REFRESH_PERSIST_KEY, refresh, remember)
}

export function clearTokens() {
  accessToken.value = null
  clearStored(ACCESS_KEY)
  clearStored(REFRESH_PERSIST_KEY)
  clearStored(REFRESH_SESSION_KEY)
}

/**
 * `Accept-Language` 用度 = 当前语种经**单源** BCP-47 映射(`locales::bcp47Of`)。
 *
 * RHODIUM_V1 D14 顺带修的既有缺陷:旧实现自写一张只映 `en`/`zh` 的表,
 * 于是 ja/ko 用户也被发成 `zh-CN` ⇒ 后端按 CR7 规则给日韩用户挑了中文邮件槽。
 * 缺省同旧行为(读不到偏好 = zh-CN),零新增未定义态。
 */
function currentLang(): string {
  return bcp47Of(lang.value)
}

/** 失败**来源档**(POLONIUM_V1 D2 / 审计 NE-01…NE-08)。分档的意义 = 文案、重试策略与
 * 归因各自正确:旧实现把「任意非 HTTP 异常」也归成 `networkError`,于是前端缺陷被
 * 伪装成网络故障(业主实报「网络异常,请稍后重试」的两个点名面即此形态)。 */
export type ApiErrorKind =
  /** 有响应,按状态码 / 稳定码分档(含 RFC 9457 `problem+json`) */
  | 'http'
  /** 无响应:连接失败 / DNS / TLS / CORS / 代理断连 */
  | 'network'
  /** 无响应且 axios 报超时(`ECONNABORTED` / `ETIMEDOUT`) */
  | 'timeout'
  /** 调用方主动取消(signal abort / axios cancel)—— **不是失败**,不出失败文案 */
  | 'aborted'
  /** **非 HTTP 异常**:组件 TypeError / i18n 缺失 / 逻辑错 —— 客户端缺陷档(NE-01) */
  | 'client'

/** 归一化 API 错误（OpenAI envelope + RFC 9457 + axum 纯文本 4xx 兜底） */
export class ApiError extends Error {
  /** 来源档(见 {@link ApiErrorKind});缺省 `http` = 有响应的常规失败 */
  readonly kind: ApiErrorKind
  readonly status: number
  readonly code: string | null
  readonly type: string | null
  /** Retry-After 秒数（429 限流） */
  readonly retryAfter: number | null
  /** STACK_V1 AU-05:后端每请求生成的 `x-request-id`(AGENTS 横切约定),吐司侧可带回作排查句柄 */
  readonly requestId: string | null
  /** 诊断原文(problem+json 的 `title — detail` / axum 纯文本体 / 非 HTTP 异常的
   *  `Name: message`)。**只进诊断环与「复制现场」**,不进吐司 —— 与机制旁白禁令同口径。 */
  readonly detail: string | null

  constructor(message: string, status: number, opts: { kind?: ApiErrorKind; code?: string | null; type?: string | null; retryAfter?: number | null; requestId?: string | null; detail?: string | null } = {}) {
    super(message)
    this.name = 'ApiError'
    this.kind = opts.kind ?? 'http'
    this.status = status
    this.code = opts.code ?? null
    this.type = opts.type ?? null
    this.retryAfter = opts.retryAfter ?? null
    this.requestId = opts.requestId ?? null
    this.detail = opts.detail ?? null
  }

  /** 会话失效类错误（401/403）：probe 与页面据此区分"登出"与限流/网络暂态 */
  get isSessionInvalid(): boolean {
    return this.status === 401 || this.status === 403
  }
}

interface ErrorEnvelope {
  error?: { message?: unknown; type?: unknown; param?: unknown; code?: unknown }
}

/** RFC 9457 `application/problem+json` 成员(RFC 9110 §3 状态码语义;NE-06)。 */
interface ProblemDetails {
  type?: unknown
  title?: unknown
  detail?: unknown
}

/** 非 HTTP 异常 → 诊断串(截断 300 字符;禁把堆栈或超长串带进有界诊断环)。 */
function describeUnknown(err: unknown): string {
  if (err instanceof Error) return `${err.name}: ${err.message}`.slice(0, 300)
  if (typeof err === 'string') return err.slice(0, 300)
  try {
    return (JSON.stringify(err) ?? String(err)).slice(0, 300)
  }
  catch {
    return String(err).slice(0, 300)
  }
}

/** 响应体若为字符串则取前 300 字符作诊断原文(纯文本 4xx/5xx / 代理 HTML 页)。 */
function bodyText(data: unknown): string | null {
  return typeof data === 'string' && data.trim() ? data.trim().slice(0, 300) : null
}

/**
 * 归一 = 单点(**QG-04**:同一处把失败现场记进有界诊断环)。
 *
 * 现场带 `x-request-id` 与稳定码 ⇒ 生产面吐司**不放**内部句柄(机制旁白禁令),但运维方
 * 要排查时,`diagnosticsDump()` 的一份复制件就是完整现场。所有失败必经本函数
 * (`api/index.ts` 刻意不外泄 `http` 实例,裸发旁路已被堵),故记一次即全覆盖。
 */
export function normalizeError(err: unknown): ApiError {
  const api = toApiError(err)
  recordFailure({ kind: 'api', error: api, code: api.code, requestId: api.requestId })
  return api
}

/** 归一化 API 错误（OpenAI envelope → RFC 9457 → 纯文本 4xx → 网络/超时/取消 → 客户端缺陷） */
function toApiError(err: unknown): ApiError {
  if (err instanceof ApiError) return err
  // 主动取消不是失败(NE-10):文档可见面无文案、无吐司,只做静默中止
  if (axios.isCancel(err)) return new ApiError('aborted', 0, { kind: 'aborted' })
  if (axios.isAxiosError(err)) {
    const status = err.response?.status ?? 0
    const data: unknown = err.response?.data
    const retryAfterHeader = err.response?.headers?.['retry-after']
    const retryAfter = retryAfterHeader != null ? Number(retryAfterHeader) || null : null
    // AU-05:后端 `x-request-id`(每请求生成)是唯一的跨端排查句柄;无响应(网络错/超时)时缺省 null。
    const rid = err.response?.headers?.['x-request-id']
    const requestId = typeof rid === 'string' && rid ? rid : null
    // ① 无响应三态:超时 / 取消 / 纯网络(NE-04 —— 旧实现三者同貌,30s 超时也报「网络异常」)
    if (!err.response) {
      const timedOut = err.code === 'ECONNABORTED' || err.code === 'ETIMEDOUT'
      return timedOut
        ? new ApiError('timeout', 0, { kind: 'timeout' })
        : new ApiError('networkError', 0, { kind: 'network', detail: err.code ? `network: ${err.code}` : null })
    }
    // ② OpenAI 信封(build 契约的本仓主轨)
    if (data && typeof data === 'object' && 'error' in (data as ErrorEnvelope)) {
      const envelope = (data as ErrorEnvelope).error
      if (envelope && typeof envelope.message === 'string') {
        return new ApiError(envelope.message, status, {
          kind: 'http',
          code: typeof envelope.code === 'string' ? envelope.code : null,
          type: typeof envelope.type === 'string' ? envelope.type : null,
          retryAfter,
          requestId,
        })
      }
    }
    // ③ RFC 9457 `application/problem+json`(NE-06):`title — detail` 进诊断环,类型 URI 记为 type
    if (data && typeof data === 'object') {
      const problem = data as ProblemDetails
      const composed = [problem.title, problem.detail]
        .filter((x): x is string => typeof x === 'string' && x.trim() !== '')
        .join(' — ')
      if (composed) {
        return new ApiError(composed.slice(0, 300), status, {
          kind: 'http',
          type: typeof problem.type === 'string' ? problem.type : null,
          retryAfter,
          requestId,
          detail: composed.slice(0, 300),
        })
      }
    }
    // ④ admin 端点在类型不匹配时返回 axum 默认纯文本 400/415/422:体文本进诊断环(NE-05)
    if (status === 400 || status === 415 || status === 422) {
      return new ApiError('badRequest', status, { kind: 'http', code: 'bad_request', requestId, detail: bodyText(data) })
    }
    // ⑤ 其余有响应失败:HTML 错误页(代理/网关)只留诊断原文,文案走 errors.unknown
    return new ApiError(err.message || 'httpError', status, { kind: 'http', retryAfter, requestId, detail: bodyText(data) })
  }
  // ⑥ 非 HTTP 异常 = 客户端缺陷档(NE-01):独立文案,不再冒充网络故障
  return new ApiError('clientError', 0, { kind: 'client', detail: describeUnknown(err) })
}

/** 后端稳定错误 code → i18n key（HARDEN_V1 T4.4；未命中回退后端 message。
 * RECTIFY_V1 §5.7:新增码启用/停用/删除/多凭据/定价/锚点族） */
const ERROR_CODE_KEYS: Record<string, MessageKey> = {
  rate_limit_exceeded: 'common.rateLimited',
  // UNBITRIUM_V1 D4(业主令⑥):网关自有上游类码(人话 toast;原文不出线)
  upstream_billing: 'common.errUpstreamBilling',
  // UNTRIHEXIUM_V1 令⑬(2026-11-19):上游配额耗尽单列码(人话 toast)
  upstream_quota_exhausted: 'common.errUpstreamQuota',
  // UNTRIHEXIUM_V1 令②:充提入口互锁(管理面 toast)
  topup_enable_requires_provider: 'common.errTopupNeedsProvider',
  topup_provider_missing: 'common.errTopupNeedsProvider',
  upstream_error: 'common.errUpstream',
  invalid_payload: 'common.errInvalidPayload',
  unsupported_parameter: 'common.errUnsupportedParam',
  channel_has_physical_models: 'common.errChannelHasModels',
  credential_not_set: 'common.errCredentialNotSet',
  secret_unavailable: 'common.errSecretUnavailable',
  // RECTIFY_V1 §5.7 新增
  route_duplicate: 'virtualModels.routeDuplicate',
  api_key_disabled: 'common.errApiKeyDisabled',
  virtual_model_name_conflict: 'common.errVirtualModelNameConflict',
  physical_model_pricing_readonly: 'common.errPhysicalModelPricingReadonly',
  physical_model_vendor_id_immutable: 'common.errPhysicalModelVendorIdImmutable',
  // PINNACLE_V1 D4/D8:锚冲突码承接;显示名拒写码 + 主密钥轮换族(D0)
  physical_model_anchor_conflict: 'common.errPhysicalModelAnchorConflict',
  physical_model_name_readonly: 'common.errPhysicalModelNameReadonly',
  physical_model_metadata_readonly: 'common.errPhysicalModelMetadataReadonly',
  initial_admin_required: 'common.errInitialAdminRequired',
  old_secret_mismatch: 'common.errOldSecretMismatch',
  invalid_new_secret: 'common.errInvalidNewSecret',
  secret_rotation_failed: 'common.errSecretRotationFailed',
  // RECTIFY_V3 D6:身份开关族 + 用户名/邮箱冲突
  registration_disabled: 'common.errRegistrationDisabled',
  login_disabled: 'common.errLoginDisabled',
  email_not_verified: 'common.errEmailNotVerified',
  email_verification_requires_email: 'common.errEmailVerificationRequiresEmail',
  username_conflict: 'common.errUsernameConflict',
  email_conflict: 'common.errEmailConflict',
  // PORTAL_V3:验证码三流程 + 自助订阅 + 邮箱池 + 前缀
  invalid_code: 'common.errInvalidCode',
  code_expired: 'common.errCodeExpired',
  username_taken: 'common.errUsernameTaken',
  username_reserved: 'common.errUsernameReserved',
  email_taken: 'common.errEmailTaken',
  email_resend_limited: 'common.errEmailResendLimited',
  email_disabled: 'common.errEmailDisabled',
  email_not_configured: 'common.errEmailNotConfigured',
  email_send_failed: 'common.errEmailSendFailed',
  // ORBIT_V1 D7:payment_unavailable 已退役(>0 价周期直订);cycle_not_offered 保留
  cycle_not_offered: 'common.errCycleNotOffered',
  invalid_cycle: 'common.errInvalidCycle',
  invalid_api_key_prefix: 'common.errApiKeyPrefix',
  // YTTERBIUM_V1 D5(令⑤,审计 YT-12):价格同步代理前缀形态码
  invalid_price_sync_proxy: 'common.errPriceSyncProxy',
  invalid_price: 'common.errInvalidPrice',
  free_multiplier_must_be_zero: 'common.errFreeMultiplierMustBeZero',
  invalid_mail_sender: 'common.errInvalidMailSender',
  // AURUM_V1 D4:订阅扣费链路
  insufficient_balance: 'aurum.plans.insufficientBalance',
  plan_cycle_conflict: 'common.errInvalidCycle',
  invalid_amount: 'aurum.wallet.invalidAmount',
  invalid_memo: 'common.badRequest',
  invalid_credential: 'common.badRequest',
  credentials_update_unsupported: 'common.badRequest',
  channel_id_required: 'common.badRequest',
  plan_cycle_required: 'common.badRequest',
  // AURUM_V1 D8:OAuth
  oauth_state_invalid: 'common.errOauthStateInvalid',
  oauth_exchange_failed: 'common.badRequest',
  oauth_provider_unconfigured: 'common.errOauthProviderUnconfigured',
  oauth_provider_not_found: 'common.badRequest',
  oauth_signup_disabled: 'common.errOauthSignupDisabled',
  oauth_provider_disabled: 'common.errOauthProviderDisabled',
  oauth_already_linked: 'common.errConflict',
  oauth_last_auth_method: 'oauth.unbindNeedsPassword',
  // OBSIDIAN_V2 要求⑩:解绑总闸关闭(服务端 403;前端入口同步隐藏,此处兜底陈旧快照)
  oauth_unbind_disabled: 'oauth.unbindDisabled',
  oauth_identity_not_found: 'common.badRequest',
  reserved_group_conflict: 'common.errConflict',
  reserved_name_conflict: 'common.errConflict',
  invalid_reserved_group: 'common.badRequest',
  // HARMONY_V1 D1/F2:内置厂商守卫族与提供商/协议校验族补全(此前回退英文原文)
  builtin_vendor_endpoint_readonly: 'common.errBuiltinEndpointReadonly',
  builtin_endpoint_immutable: 'common.errBuiltinEndpointImmutable',
  builtin_endpoint_last_active: 'common.errBuiltinEndpointLastActive',
  builtin_vendor_base_url_readonly: 'common.errBuiltinBaseUrlReadonly',
  // ORION_V1 D14:候选全停用(新稳定 code)
  model_inactive: 'common.errModelInactive',
  // ORION 收口:用户级并发上限饱和
  concurrency_limit_exceeded: 'common.errConcurrencyLimit',
  builtin_vendor_manual_endpoints_only: 'common.errBuiltinEndpointReadonly',
  endpoints_conflict_base_url: 'common.badRequest',
  endpoints_update_unsupported: 'common.badRequest',
  staged_flows_update_unsupported: 'common.badRequest',
  upstream_oauth_pending: 'common.badRequest',
  channel_slug_conflict: 'common.errChannelSlugConflict',
  invalid_endpoint: 'common.badRequest',
  invalid_protocol: 'common.errInvalidProtocol',
  protocol_not_supported_by_vendor: 'common.errProtocolNotSupportedByVendor',
  protocol_not_supported_by_model: 'common.errProtocolNotSupportedByVendor',
  vendor_config_unknown_field: 'common.badRequest',
  vendor_config_missing_field: 'common.badRequest',
  invalid_vendor_config: 'common.badRequest',
  vendor_unavailable: 'common.badRequest',
  invalid_max_concurrency: 'common.badRequest',
  invalid_plan_limit: 'common.badRequest',
  // VERTEX_V1 D1:模态门禁 / 目录元数据错误码随能力感知退役(禁回潮)
  // VERTEX_V1 D6:默认计划守卫稳定码随概念退役(禁回潮,见审计 VX7)
  // CREST_V1 D6:兑换码消费面错误码收口(管理侧删/停守卫已退役,核销路径保留)
  redeem_used: 'common.errRedeemUsed',
  redeem_inactive: 'common.errRedeemInactive',
  redeem_invalid: 'common.errRedeemInvalid',
  upstream_invalid_response: 'common.errUpstreamInvalidResponse',
  authentication_required: 'common.errAuthenticationRequired',
}

/** 稳定码 → 展示键(与 `apiErrorMessage` **同两轨**,只是不翻译):
 *  手工映射表优先,其次 `errCodes.<码>` 直查(键名即码)。未知码 = `undefined`。 */
export function errorKeyForCode(code: string | null | undefined): MessageKey | undefined {
  if (!code) return undefined
  const byCode = ERROR_CODE_KEYS[code]
  if (byCode) return byCode
  // STRATUM_V1 D11(业主要求⑩):`scripts/i18n_error_codes.mjs` 对账码源 ⊆ 词典
  return hasMsg(`errCodes.${code}`) ? `errCodes.${code}` as MessageKey : undefined
}

/**
 * STACK_V1 FM-12:服务端稳定码落到**字段位**。旧形态 409 `username_taken` /
 * `email_taken` 只进吐司,字段下永久空白(用户不知道该改哪一格)。
 * `map` 由调用页声明「哪个码归哪个字段」⇒ 不存在通用猜字段的第二条真相。
 * 未带码 / 码不在词典 / 码未声明归属 ⇒ 返回空对象(吐司面照旧兜底,零双消息)。
 */
export function fieldErrors(err: unknown, map: Record<string, string>): Record<string, string> {
  const e = normalizeError(err)
  const field = e.code ? map[e.code] : undefined
  const key = errorKeyForCode(e.code)
  return field && key ? { [field]: key } : {}
}

/**
 * 面向 UI 的错误文案：**先按来源档**（超时/网络/取消/客户端缺陷），再按稳定 code
 * 出本地化文案（429 用 Retry-After 秒数），末路回落 errors.unknown。
 * HORIZON_V1 D7(TST-07):末路不再直吐后端英文原文;未映射稳定码附 `(code)` 便于
 * 支持排查,并保持映射表为覆盖目标。
 * POLONIUM_V1 D2(NE-01/04/06):来源档优先 —— 客户端缺陷(非 HTTP 异常)有专属文案,
 * 不再被渲染成「网络异常」;取消档不出失败文案。
 */
export function apiErrorMessage(err: unknown): string {
  const e = normalizeError(err)
  if (e.kind === 'timeout') return t('common.timeoutError')
  if (e.kind === 'network') return t('common.networkError')
  if (e.kind === 'aborted') return t('common.abortedError')
  if (e.kind === 'client') return t('common.clientError')
  if (e.code === 'rate_limit_exceeded') {
    return t('common.rateLimited', { seconds: e.retryAfter ?? 60 })
  }
  const key = errorKeyForCode(e.code)
  if (key) return t(key)
  if (e.message === 'badRequest') return t('common.badRequest')
  if (e.message === 'networkError') return t('common.networkError')
  const fallback = t('errors.unknown')
  // 机制旁白收口:内部码只在开发构建附带(生产吐司禁出现 `(...code)` 串;
  // 未映射码由对账脚本挡在合入前,不靠把码暴露给用户来排查)
  return import.meta.env.DEV && e.code ? `${fallback} (${e.code})` : fallback
}

/**
 * OAuth 绑定/回调流 401 语境化文案(SPECTRUM_V1 D8 F2)。
 * 后端 `invalid_credentials` 一支三消息:JWT 缺失/过期(会话问题 →
 * sessionExpired)、link-start 当前密码错误(表单校验语境 → 专码)。
 * 不入 ERROR_CODE_KEYS 全局表 —— 该码在 /auth/me 等场景语义是会话失效,
 * 全局映射「用户名或密码错误」会误标。
 */
export function oauthErrorMessage(err: unknown): string {
  const e = normalizeError(err)
  if (e.code === 'invalid_credentials') {
    if (e.message === 'missing bearer token' || e.message === 'invalid or expired access token') {
      return t('auth.sessionExpired')
    }
    if (e.message === 'current password is incorrect') {
      return t('oauth.currentPasswordWrong')
    }
  }
  return apiErrorMessage(e)
}

type UnauthorizedListener = () => void
const unauthorizedListeners: UnauthorizedListener[] = []

/** 刷新失败（会话彻底失效）时广播；session store 注册跳登录逻辑 */
export function onUnauthorized(listener: UnauthorizedListener): () => void {
  unauthorizedListeners.push(listener)
  return () => {
    const i = unauthorizedListeners.indexOf(listener)
    if (i >= 0) unauthorizedListeners.splice(i, 1)
  }
}

export const http = axios.create({
  baseURL: '',
  timeout: 30_000,
})

/**
 * 匿名请求标记:该请求**不带** JWT、也**不进** 401 刷新链。
 *
 * STACK_V1 AU-02:取代旧的两枚 URL 前缀豁免表(`startsWith` 猜语义)。前缀表是
 * SPECTRUM D8 那次 OAuth 401 的机制本体 —— 当年只删了一条字面量,机制仍在:
 * 任何 `/api/v1/auth/login-*` 之类新端点会被静默豁免或静默纳入。口径与 axios 官方一致
 * = per-request 显式配置。`_hadAuth/_retried` 一并入声明,免得各处再写 cast。
 */
declare module 'axios' {
  export interface AxiosRequestConfig {
    anonymous?: boolean
    _hadAuth?: boolean
    _retried?: boolean
  }
}

http.interceptors.request.use((config) => {
  if (accessToken.value && !config.anonymous) {
    config.headers.Authorization = `Bearer ${accessToken.value}`
    config._hadAuth = true
  }
  // 语种头恒发:注册/登录请求的验证邮件槽要按 Accept-Language 挑(GRANITE/CR7)
  config.headers['Accept-Language'] = currentLang()
  return config
})

/**
 * 刷新结果三态（IRIDIUM_V1 D1.3 / IR-A01 / IR-A03）。
 *
 * 旧形 `catch { return false }` 把「会话确实失效」与「服务瞬态」压成同一个
 * 布尔：一次 500/429/网络抖动就会 `clearTokens()` + 全员登出，而服务端此时
 * 手里的 refresh token 仍然有效 —— 用户被迫重登，正是「隔一段时间掉登录」的
 * 前端放大器。三态后：只有**确定性失效**才清 token。
 */
type RefreshOutcome = 'ok' | 'invalid' | 'transient'

/** 确定性失效码闭集（服务端稳定码；未列出的 401 一律按 invalid 处理） */
const TERMINAL_REFRESH_CODES = new Set([
  'refresh_invalid',
  'refresh_expired',
  'refresh_reused', // 旧服务端（无状态化之前）
  'session_revoked',
  'account_disabled',
])

function classifyRefreshError(error: unknown): RefreshOutcome {
  const status = (error as { response?: { status?: number, data?: { error?: { code?: string } } } })
    ?.response?.status
  const code = (error as { response?: { data?: { error?: { code?: string } } } })
    ?.response?.data?.error?.code
  // 无响应 = 网络/超时；429 = 节流；5xx = 服务瞬态 ⇒ 保留令牌，下一次再试
  if (status === undefined || status === 429 || status >= 500) return 'transient'
  if (status === 401) {
    // 新服务端会带稳定码；旧服务端无码时按失效处理（保守：避免反复无效刷新）
    return code && !TERMINAL_REFRESH_CODES.has(code) ? 'transient' : 'invalid'
  }
  return 'transient'
}

let refreshInFlight: Promise<RefreshOutcome> | null = null

/** 裸 axios 刷新（绕开实例拦截器）；成功写回双 token，返回三态结果 */
async function postRefresh(refresh: string): Promise<RefreshOutcome> {
  try {
    const { data } = await axios.post<{ access_token: string, refresh_token: string }>(
      '/api/v1/auth/refresh',
      { refresh_token: refresh },
    )
    // 记住我策略沿用原存储位置（refresh 在 localStorage 即 remember）
    const remember = hasPersistentRefresh()
    storeTokens(data.access_token, data.refresh_token, remember)
    return 'ok'
  }
  catch (e) {
    return classifyRefreshError(e)
  }
}

/** 单飞刷新：并发 401 只触发一次 /auth/refresh；返回三态结果 */
function refreshOnce(): Promise<RefreshOutcome> {
  if (!refreshInFlight) {
    refreshInFlight = (async (): Promise<RefreshOutcome> => {
      // 刷新前重读存储：其他标签页可能已完成刷新（多标签页共享 localStorage）
      const refresh = loadRefreshToken()
      if (!refresh) return 'invalid'
      const first = await postRefresh(refresh)
      if (first !== 'invalid') return first
      // 旧服务端（jti 单次消费）下并发标签页会收到 refresh_reused：若存储里的
      // token 已被获胜标签页换掉，用新 token 重试一次；仍失效则确属会话死亡。
      const newer = loadRefreshToken()
      if (newer && newer !== refresh) return postRefresh(newer)
      return 'invalid'
    })().finally(() => {
      refreshInFlight = null
    })
  }
  return refreshInFlight
}

http.interceptors.response.use(
  (res: AxiosResponse) => res,
  async (error: AxiosError) => {
    const config = error.config
    // UNBIOCTIUM 批2(令⑰):blob 下载(`responseType:'blob'`)的 JSON 错误信封
    // 会被 axios 包成 Blob ⇒ toApiError 各分支全脱靶,一切下载失败都渲染成
    // 兜底「操作失败」。此处单点解包(`text()` 需异步域,toApiError 同步签名
    // 不动);非 JSON 错误体(HTML 错误页等)原样上抛走既有兜底。
    if (config?.responseType === 'blob' && error.response?.data instanceof Blob) {
      try {
        const parsed: unknown = JSON.parse(await error.response.data.text())
        if (parsed && typeof parsed === 'object') error.response.data = parsed
      }
      catch {
        // 非 JSON 错误体原样上抛,由 toApiError 既有分支处置
      }
    }
    if (
      error.response?.status === 401
      && config
      && !config._retried
      // 仅对「发出时携带过 JWT」的非匿名请求尝试刷新重试;匿名请求
      // (login/register/refresh 表单自身、login 模式 OAuth 回调)的 401 语义是
      // 凭据/state 问题,直抛页面自行呈现,不进刷新-清 token-跳登录链
      && config._hadAuth
      && !config.anonymous
    ) {
      const outcome = await refreshOnce()
      if (outcome === 'ok') {
        config._retried = true
        config.headers = config.headers ?? {}
        config.headers.Authorization = `Bearer ${accessToken.value}`
        return http.request(config)
      }
      // IRIDIUM_V1 D1.3:只有确定性失效才登出；瞬态错误保留令牌并抛给页面重试
      if (outcome === 'invalid') {
        clearTokens()
        unauthorizedListeners.forEach(fn => fn())
      }
    }
    throw error
  },
)

/**
 * **fetch 腿的鉴权单源**(STACK_V1 SE-01)。
 *
 * SSE 流式读体需要 `Response.body`(axios 在浏览器走 XHR/adaptor,拿不到可读流),
 * 因此它必须用 `fetch` —— 但「用 fetch」不等于「另起一套鉴权」。旧形态在
 * `sse.ts` 里自取 `accessToken` 拼头,后果是 **401 不进单飞刷新**:access TTL 15min,
 * 用户在调试台停留超时后直接失败且必须重登。本函数把注入与刷新语义收回唯一实现:
 * 头与 axios 同源、401 经 `refreshOnce()` 后**同请求重放一次**、刷新失败清 token 并广播。
 */
export async function authorizedFetch(url: string, init: RequestInit = {}): Promise<Response> {
  const send = (token: string | null) => fetch(url, {
    ...init,
    headers: {
      ...(init.headers as Record<string, string> | undefined),
      'Accept-Language': currentLang(),
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
  })
  let res = await send(accessToken.value)
  if (res.status === 401 && accessToken.value) {
    const outcome = await refreshOnce()
    if (outcome === 'ok') {
      res = await send(accessToken.value)
    }
    else if (outcome === 'invalid') {
      clearTokens()
      unauthorizedListeners.forEach(fn => fn())
    }
    // transient：保留令牌，调用方按失败处理并可重试
  }
  return res
}
