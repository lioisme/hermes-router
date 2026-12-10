/**
 * 身份策略前端单源(HORIZON_V1 D5,REQ-03 / NM-36)。
 *
 * 用户名/密码的**长度域与字符集档位**是运行时 settings(GRANITE_V1 D12),
 * 旧形态是表单里写死 `.min(8)`/`.max(64)` —— 管理员改设置后前端继续按旧边界
 * 放行或拦截,与服务端判定分叉。本期边界一律取自
 * `GET /public/config` 的 `validation` 组(经 `stores/ui.ts` 快照),
 * 本文件只保留**未升级/离线后端的编译期回落值**(与 Rust
 * `USERNAME_POLICY_DEFAULT` / `PASSWORD_POLICY_DEFAULT` 逐字段同值)。
 *
 * 镜像口径 = `account::validation::{UsernamePolicy,PasswordPolicy}::validate`:
 * 用户名先 trim 再按字符数计,`free` 档仍强制「无空白 + 无 `@`」。
 */
import type { PublicValidationDto, UsernameCharsetKind } from '@/api'
import { t, type MessageKey } from '@/locales'

export interface IdentityPolicy {
  usernameMin: number
  usernameMax: number
  usernameCharset: UsernameCharsetKind
  passwordMin: number
  passwordMax: number
  requireUpper: boolean
  requireLower: boolean
  requireDigit: boolean
  requireSymbol: boolean
}

/** 回落缺省 = Rust 编译期缺省(逐字段对齐;非「第二事实源」而是离线兜底面) */
export const IDENTITY_POLICY_DEFAULT: IdentityPolicy = {
  usernameMin: 4,
  usernameMax: 7,
  usernameCharset: 'alnum',
  passwordMin: 8,
  passwordMax: 128,
  requireUpper: true,
  requireLower: true,
  requireDigit: true,
  requireSymbol: false,
}

const CHARSET_VALUES: readonly UsernameCharsetKind[] = ['alnum', 'alnum_underscore', 'free']

function num(v: unknown, fallback: number): number {
  return typeof v === 'number' && Number.isFinite(v) && v > 0 ? Math.trunc(v) : fallback
}

function bool(v: unknown, fallback: boolean): boolean {
  return typeof v === 'boolean' ? v : fallback
}

function charset(v: unknown, fallback: UsernameCharsetKind): UsernameCharsetKind {
  return typeof v === 'string' && (CHARSET_VALUES as readonly string[]).includes(v)
    ? (v as UsernameCharsetKind)
    : fallback
}

/** 线上 DTO → 前端策略(逐字段容错;缺字段/坏字段回落编译期缺省)。 */
export function identityPolicyFromPublic(v: PublicValidationDto | undefined): IdentityPolicy {
  const d = IDENTITY_POLICY_DEFAULT
  if (!v) return d
  const min = num(v.username_min, d.usernameMin)
  const maxRaw = num(v.username_max, d.usernameMax)
  const pmin = num(v.password_min, d.passwordMin)
  const pmaxRaw = num(v.password_max, d.passwordMax)
  return {
    usernameMin: min,
    // 服务端 `max.max(min)` 同款钳制(坏配置不得产出 min>max 的不可满足表单)
    usernameMax: Math.max(min, maxRaw),
    usernameCharset: charset(v.username_charset, d.usernameCharset),
    passwordMin: pmin,
    passwordMax: Math.max(pmin, pmaxRaw),
    requireUpper: bool(v.password_require_upper, d.requireUpper),
    requireLower: bool(v.password_require_lower, d.requireLower),
    requireDigit: bool(v.password_require_digit, d.requireDigit),
    requireSymbol: bool(v.password_require_symbol, d.requireSymbol),
  }
}

/** 字符数(镜像 Rust `chars().count()`;码点计数,非 UTF-16 单元) */
function charCount(s: string): number {
  return [...s].length
}

/** 用户名长度是否合法(镜像 `UsernamePolicy::validate` 的长度段:先 trim 再计字符数)。 */
export function usernameLengthOk(name: string, p: IdentityPolicy): boolean {
  const len = charCount(name.trim())
  return len >= p.usernameMin && len <= p.usernameMax
}

/** 用户名字符集是否合法(镜像三档谓词;`free` 档仍禁空白与 `@`)。 */
export function usernameCharsetOk(name: string, p: IdentityPolicy): boolean {
  const n = name.trim()
  if (p.usernameCharset === 'free') return !/\s/.test(n) && !n.includes('@')
  const extra = p.usernameCharset === 'alnum_underscore' ? /[a-z0-9_]/i : /[a-z0-9]/i
  return [...n].every(c => extra.test(c))
}

/** 密码长度是否合法(镜像 `PasswordPolicy::validate` 的长度段:不 trim,按码点计)。 */
export function passwordLengthOk(pw: string, p: IdentityPolicy): boolean {
  const n = charCount(pw)
  return n >= p.passwordMin && n <= p.passwordMax
}

/** 密码缺失的字符类别(按服务端四布尔逐类判定;全满足 = 空数组)。 */
export function passwordMissingClasses(pw: string, p: IdentityPolicy): Array<'upper' | 'lower' | 'digit' | 'symbol'> {
  const out: Array<'upper' | 'lower' | 'digit' | 'symbol'> = []
  if (p.requireUpper && !/[A-Z]/.test(pw)) out.push('upper')
  if (p.requireLower && !/[a-z]/.test(pw)) out.push('lower')
  if (p.requireDigit && !/[0-9]/.test(pw)) out.push('digit')
  if (p.requireSymbol && !/[^A-Za-z0-9]/.test(pw)) out.push('symbol')
  return out
}

// ─── 提示文案构件({charset} / {rules} 插值源;随语言切换即时重算)─────────────

const CHARSET_KEYS: Record<UsernameCharsetKind, MessageKey> = {
  alnum: 'validation.usernameAlnum',
  alnum_underscore: 'validation.usernameAlnumUnderscore',
  free: 'validation.usernameFree',
}

const CLASS_KEYS: Record<'upper' | 'lower' | 'digit' | 'symbol', MessageKey> = {
  upper: 'validation.classUpper',
  lower: 'validation.classLower',
  digit: 'validation.classDigit',
  symbol: 'validation.classSymbol',
}

/** 类别 → 策略开关字段名(镜像 `PasswordPolicy` 四布尔)。 */
const CLASS_FLAGS: Record<'upper' | 'lower' | 'digit' | 'symbol', keyof IdentityPolicy> = {
  upper: 'requireUpper',
  lower: 'requireLower',
  digit: 'requireDigit',
  symbol: 'requireSymbol',
}

/** 字符集档位的文案(填进 `{charset}` 位)。 */
export function usernameCharsetText(p: IdentityPolicy): string {
  return t(CHARSET_KEYS[p.usernameCharset])
}

/** 必需字符类别的短语列表(填进 `{rules}` 位;全关 = 空串)。 */
export function passwordRulesText(p: IdentityPolicy): string {
  const required = (Object.keys(CLASS_KEYS) as Array<'upper' | 'lower' | 'digit' | 'symbol'>)
    .filter(c => p[CLASS_FLAGS[c]] === true)
    .map(c => t(CLASS_KEYS[c]))
  return required.join(t('validation.classJoin'))
}

/** `auth.newUsernameRules` 的插值参数(消费页零组装)。 */
export function usernameHintParams(p: IdentityPolicy): Record<string, string | number> {
  return { min: p.usernameMin, max: p.usernameMax, charset: usernameCharsetText(p) }
}

/** `auth.passwordRules` / `users.*PasswordHint` 的插值参数。 */
export function passwordHintParams(p: IdentityPolicy): Record<string, string | number> {
  return { min: p.passwordMin, rules: passwordRulesText(p) }
}
