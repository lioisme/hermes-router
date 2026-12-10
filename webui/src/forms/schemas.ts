import { z } from 'zod'
import { getActivePinia } from 'pinia'
import {
  IDENTITY_POLICY_DEFAULT,
  passwordLengthOk,
  usernameCharsetOk,
  usernameLengthOk,
  type IdentityPolicy,
} from '@/lib/domain/policy'
import { isValidVerificationCode } from '@/lib/domain/verification'
import { isFullUserAgent } from '@/lib/domain/userAgent'
import { usePublicConfigStore } from '@/stores/public-config'
import { v, vMsg } from '@/composables/useZodForm'

/** 校验消息一律使用 i18n key（展示层 t() 翻译） */

/**
 * HORIZON_V1 D5(NM-36):身份校验边界单源 —— 长度域与字符集档位是运行时
 * settings(GRANITE_V1 D12),旧形态在表单里写死 `.min(8)`/`.max(64)`,
 * 管理员改设置后前后端判定分叉。现一律读 `GET /public/config` 的 `validation`
 * 组(经 ui store 快照);pinia 未装配(单测/模块求值)= 编译期回落缺省。
 */
function identityPolicy(): IdentityPolicy {
  return getActivePinia() ? usePublicConfigStore().validationPolicy : IDENTITY_POLICY_DEFAULT
}

/** OTP 位数(ZENITH_V1 D5 同源;文案 `{digits}` 与校验共用) */
function codeDigits(): number {
  return getActivePinia() ? usePublicConfigStore().verification.codeLength : 6
}

/** 用户名规则(镜像 `UsernamePolicy::validate`:trim 后按码点计长 + 字符集档位) */
function usernameField(p: IdentityPolicy) {
  return z.string()
    .min(1, v.required)
    .refine(s => usernameLengthOk(s, p), vMsg('validation.lengthRange', {
      min: p.usernameMin,
      max: p.usernameMax,
    }))
    .refine(
      s => usernameCharsetOk(s, p),
      p.usernameCharset === 'alnum'
        ? 'validation.usernameAlnum'
        : p.usernameCharset === 'alnum_underscore'
          ? 'validation.usernameAlnumUnderscore'
          : 'validation.usernameFree',
    )
}

/** 密码规则(镜像 `PasswordPolicy::validate`:码点长度 + 四布尔逐类判定) */
function passwordField(p: IdentityPolicy) {
  let field = z.string()
    .min(1, v.required)
    .refine(s => passwordLengthOk(s, p), vMsg('validation.lengthRange', {
      min: p.passwordMin,
      max: p.passwordMax,
    }))
  if (p.requireUpper) field = field.refine(s => /[A-Z]/.test(s), 'validation.requireUpper')
  if (p.requireLower) field = field.refine(s => /[a-z]/.test(s), 'validation.requireLower')
  if (p.requireDigit) field = field.refine(s => /[0-9]/.test(s), 'validation.requireDigit')
  if (p.requireSymbol) field = field.refine(s => /[^A-Za-z0-9]/.test(s), 'validation.requireSymbol')
  return field
}

export const loginSchema = z.object({
  username: z.string().min(1, v.required),
  password: z.string().min(1, v.required),
})

// VERTEX_V1 D1:模态闭集校验原语已随网关能力感知(REQ-01/02)整体退役。

function makePasswordFields(p: IdentityPolicy) {
  return {
    password: passwordField(p),
    confirmPassword: z.string().min(1, v.required),
  }
}

function withPasswordConfirm<T extends z.ZodRawShape>(schema: z.ZodObject<T>) {
  return schema.refine(data => (data as Record<string, unknown>).password === (data as Record<string, unknown>).confirmPassword, {
    message: v.passwordMismatch,
    path: ['confirmPassword'],
  })
}

/** 注册 schema 工厂(ATLAS_V1 D4:emailEnabled=false 时注册零邮箱 ——
 * email 字段整体缺席;开启时必填且校验。
 * HORIZON_V1 D5:身份边界随服务端 settings ⇒ 调用期构造,禁模块级快照)。 */
export function makeRegisterSchema(emailEnabled: boolean, p = identityPolicy()) {
  return withPasswordConfirm(z.object({
    username: usernameField(p),
    // 形状恒定含 email(关闭态 = 可选且允许空串):旧形态按开关**增删键** ⇒ schema 类型
    // 成了两支的 union,值轨无法派生类型(FM-03);服务端对关闭态的邮箱本就整体忽略。
    email: emailEnabled
      ? z.string().min(1, v.required).max(254, v.email).pipe(z.email(v.email))
      : z.union([z.literal(''), z.string().max(254, v.email).pipe(z.email(v.email))]).optional(),
    ...makePasswordFields(p),
  }))
}

/** 缺省策略下的注册 schema(单测/无 store 场景;生产面用工厂 + getter) */
export const registerSchema = makeRegisterSchema(true, IDENTITY_POLICY_DEFAULT)

/**
 * 上游模型(VENDOR_V1 D6:channelSchema/channelEditSchema 退役 —— 提供商表单
 * 已 schema 驱动重建,渠道校验收敛于服务端 validate_vendor_config + 页面内联校验)。
 */

export const physicalModelSchema = z.object({
  // RECTIFY_V3 D2:Select 值域统一 string(回填 String(id)、提交 Number(v))
  channel_id: z.string().min(1, v.required),
  name: z.string().min(1, v.required),
  // CALIBER_V1:价格列为只读成本参考(表单不回填/提交);按张计价字段已退役
})

/** 平台模型三价输入(FM-10 数值轨 = `app/NumberInput` ⇒ 值即 number):
 *  空输入 = undefined,提交时按「空 = 0(免费语义)」归一(`platformModelForm::pricePayload`)。
 *  负价前端就地拦截(与后端 400 invalid_price 同源;HARMONY D3/F7 口径不变)。
 *  ⚠ 旧「把 number 归一为文本以治原生 number 输入逐键 looseToNumber」的 preprocess 补丁
 *  随该输入形态一并退役 —— 字符串轨不再有宿主。 */
const priceInput = z.number({ message: v.number }).min(0, v.min0).optional()
/** LAWRENCIUM_V1 D5(令⑧):倍率域 [0, 1000](1.0 = 1×;服务端再按 ppm 量化)。 */
const multiplierInput = z.number({ message: v.number }).min(0, v.min0).max(1000).optional()

export const virtualModelSchema = z.object({
  name: z.string().min(1, v.required),
  description: z.string().optional(),
  input_price: priceInput,
  output_price: priceInput,
  cache_price: priceInput,
  // LAWRENCIUM_V1 D5(令⑧):基准价 + 收购/出售双倍率(有效价 = 基准 × 倍率)
  sale_multiplier: multiplierInput,
  purchase_multiplier: multiplierInput,
  // PLATINUM_V2 D4:描述性元数据(目录/呈现;不参与请求准入)
  context_window: z.number().int().min(1).optional(),
  max_output_tokens: z.number().int().min(1).optional(),
  // WO-164 令⑤:自由标签(逗号分隔输入;提交时拆分/去重,上限由后端 400 兜底)
  tags: z.string().optional(),
  // WO-164 令④:元数据同步锁(1 = 目录同步不覆写上下文/模态)
  metadata_sync_locked: z.boolean().default(false),
  // 15D D02:计价模式(per_token 按量缺省 / per_request 按次;按次 = 应付恒为单价)
  pricing_mode: z.enum(['per_token', 'per_request']),
  // 15D D02:按次单价(USD/call;per_request 模式下的应付恒值) —— 与三价同域
  price_per_request: priceInput,
  // PROMETHIUM_V1 D8(业主第五十五次令⑫改判):「类型」= 必选(普通/测试/免费),
  // 创建缺省 'normal'(fillForm 铸造与 API unwrap_or("normal") 同值);V355/V352 承继
  model_tier: z.enum(['normal', 'test', 'free']),
  // STACK_V1 FM-08:启停位与实体同表单 ⇒ 必须在同一状态源内(旧「游离 ref」= 一份表单两份真相)
  is_active: z.boolean(),
  // YTTERBIUM_V1 D5(业主令⑤「同步可管理」):同步锁入表(与实体同表单,禁游离 ref)
  price_sync_locked: z.boolean().default(false),
})
  // ROENTGENIUM TG07:免费档售出倍率仅 0(档位倍率约束,与后端
  // `free_multiplier_must_be_zero` 同源;免费/测试缺省 0 ⇒ undefined 视作 0)
  .refine(
    (data) =>
      data.model_tier !== 'free' ||
      ((data.sale_multiplier ?? 0) === 0 && (data.purchase_multiplier ?? 0) === 0),
    { message: vMsg('validation.freeMultiplierZero') },
  )

export const planSchema = z.object({
  name: z.string().min(1, v.required),
  description: z.string().optional(),
  // STACK_V1 FM-08:启停位入表(与 virtualModelSchema 同规则,禁游离 ref)
  is_active: z.boolean(),
})

/** STACK_V1 FM-06:提供商渠道实体字段单源(旧形态 = 全站最大表单无 schema,
 *  「未选厂商」与「UA 形态不合」各写一处 toast,字段位永久空白)。
 *  `uaRequired` 来自厂商 manifest 的 UA 策略(声明面,非页面常量);形态判据复用
 *  `lib/userAgent::isFullUserAgent` 前端单源 —— 裁决仍以服务端 400 为权威。
 *  `slug` 空串 = 「由驱动名派生」的服务端语义,故此处不设非空。 */
/** UA 形态单源字段(页面「即时禁用」与 schema 校验同吃一枚 ⇒ 不存在两套判据)。 */
export const userAgentField = z.string().refine(isFullUserAgent, 'channels.uaInvalid')

export function channelSchema(uaRequired: boolean) {
  return z.object({
    slug: z.string(),
    vendor: z.string().min(1, v.required),
    max_concurrency: z.number({ message: v.number }).int(v.integer).min(0, v.min0),
    user_agent: uaRequired ? userAgentField : z.string(),
    is_active: z.boolean(),
  })
}

/** 发件邮箱池(PORTAL_V3 D9;STACK_V1 FM-07:页内 `formInvalid()` 五条件并入 schema)。
 *  `requirePassword` = 创建态(true)/编辑态(false:留空即后端「保留原密文」兜底,D6 口径)。
 *  端口空值 = 587 缺省语义留在 payload(`port ?? 587`),故此处 optional 而非 required。 */
export function mailSenderSchema(requirePassword: boolean) {
  return z.object({
    label: z.string().min(1, v.required),
    host: z.string().min(1, v.required),
    port: z.number({ message: v.number }).int(v.integer).min(1, vMsg('validation.intRange', { min: 1, max: 65535 })).max(65535, vMsg('validation.intRange', { min: 1, max: 65535 })).optional(),
    username: z.string().min(1, v.required),
    password: requirePassword ? z.string().min(1, v.required) : z.string(),
    from_address: z.string().min(1, v.required),
    tls: z.enum(['none', 'starttls', 'tls']),
    is_enabled: z.boolean(),
  })
}

// LANTHANUM_V1 D2(WO-110 TG10):订阅计划域整体退役后的死导出清零 ——
// 计划限额/周期价/配额窗三枚域常量与可选域 helper 全仓零消费方(grep 实证),
// 随域消解退役;服务端对应域早于本批关闭。

export const subscribeSchema = z.object({  // RECTIFY_V3 D2:Select 值域统一 string(回填 String(id)、提交 Number(v))
  plan_id: z.string().min(1, v.required),
  start_date: z.string().optional(),
  end_date: z.string().min(1, v.required),
})

/** HORIZON_V1 D5:零参工厂 = `useZodForm(fn)` 直接吃(每次校验现取边界),
 *  消费面 import 零改动。 */
export function passwordSchema() {
  return z.object({ password: passwordField(identityPolicy()) })
}

/** 管理员创建用户(ATLAS_V1 D7):username + 初始密码 + 可选邮箱(空串 = 不绑定) */
export function adminCreateUserSchema() {
  return z.object({
    username: usernameField(identityPolicy()),
    password: passwordField(identityPolicy()),
    email: z.union([z.literal(''), z.string().max(254, v.email).pipe(z.email(v.email))]),
  })
}

// ─── PORTAL_V3:验证码三流程 + 自助资料 ──────────────────────────────────────

/** 数字验证码(input-otp 定长输入;位数随 settings,ZENITH_V1 D5 单源;
 *  HORIZON D5/NM-38:提示文案的 `{digits}` 同源插值) */
export function verifyCodeSchema() {
  return z.object({
    code: z.string().refine(isValidVerificationCode, vMsg('validation.codeRule', { digits: codeDigits() })),
  })
}

/** 忘记密码第二步:码 + 新密码 + 两遍确认(要求⑦) */
export function forgotResetSchema() {
  const p = identityPolicy()
  return z
    .object({
      code: z.string().refine(isValidVerificationCode, vMsg('validation.codeRule', { digits: codeDigits() })),
      password: passwordField(p),
      confirmPassword: z.string().min(1, v.required),
    })
    .refine(data => data.password === data.confirmPassword, {
      message: v.passwordMismatch,
      path: ['confirmPassword'],
    })
}

/** 忘记密码第一步:用户名或邮箱 */
export const forgotRequestSchema = z.object({
  username_or_email: z.string().min(1, v.required),
})

/** 验证邮箱页:定位 + 码 */
export function emailVerifySchema() {
  return z.object({
    username_or_email: z.string().min(1, v.required),
    code: z.string().refine(isValidVerificationCode, vMsg('validation.codeRule', { digits: codeDigits() })),
  })
}

/** 自助改密:旧密码 + 新密码 + 两遍确认(要求⑦;成功后全端登出)。
 * AURUM_V1 D8:current_password 允许空串 —— 无密码账号(OAuth-only)首次设密
 * 免验当前密码(后端 verify_current_password 对空哈希直通,错误口令仍 401 权威)。 */
export function changePasswordSchema() {
  const p = identityPolicy()
  return z
    .object({
      current_password: z.string(),
      password: passwordField(p),
      confirmPassword: z.string().min(1, v.required),
    })
    .refine(data => data.password === data.confirmPassword, {
      message: v.passwordMismatch,
      path: ['confirmPassword'],
    })
}

/** 自助改名(带当前密码确认 — 用户已拍板) */
export function changeUsernameSchema() {
  return z.object({
    username: usernameField(identityPolicy()),
    current_password: z.string().min(1, v.required),
  })
}

/** 换绑第一步:新邮箱 + 当前密码确认 */
export const changeEmailSchema = z.object({
  new_email: z.string().min(1, v.required).max(254, v.email).pipe(z.email(v.email)),
  current_password: z.string().min(1, v.required),
})

/** 换绑第二步:新邮箱 + 码(target 绑定校验) */
export function changeEmailConfirmSchema() {
  return z.object({
    new_email: z.string().min(1, v.required).max(254, v.email).pipe(z.email(v.email)),
    code: z.string().refine(isValidVerificationCode, vMsg('validation.codeRule', { digits: codeDigits() })),
  })
}

/**
 * STACK_V1 FM-12:身份类稳定码 → 字段位的**单源**归属表(服务端 4xx 带码,
 * 旧形态只进吐司 ⇒ 字段位永久空白,用户看不出该改哪一格)。
 * 页面按自己的字段名覆写(如验证码页把码落 `code`),禁各页另写一份码表。
 */
export const IDENTITY_FIELD_ERRORS: Record<string, string> = {
  username_taken: 'username',
  username_reserved: 'username',
  username_conflict: 'username',
  invalid_username: 'username',
  invalid_username_policy: 'username',
  email_taken: 'email',
  email_conflict: 'email',
  email_required: 'email',
  invalid_email: 'email',
  email_domain_not_allowed: 'email',
  email_disposable_not_allowed: 'email',
  email_alias_not_allowed: 'email',
  invalid_password: 'password',
  invalid_password_policy: 'password',
  password_min_length: 'password',
  password_max_length: 'password',
  password_require_upper: 'password',
  password_require_lower: 'password',
  password_require_digit: 'password',
  password_require_symbol: 'password',
}

/** 验证码类流程的码归属(码字段名各页一致 = `code`)。 */
export const CODE_FIELD_ERRORS: Record<string, string> = {
  invalid_code: 'code',
  code_expired: 'code',
  code_used: 'code',
  code_attempts_exceeded: 'code',
}

/** 单源归属表 + 页面局部改字段名(如验证码页标识位叫 `username_or_email`)。 */
export function identityFieldErrors(over: Record<string, string> = {}): Record<string, string> {
  return { ...IDENTITY_FIELD_ERRORS, ...CODE_FIELD_ERRORS, ...over }
}
