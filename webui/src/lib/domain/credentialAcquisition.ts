/**
 * 凭证提交方式(acquisition)的**呈现单源**(LAWRENCIUM_V1 D2 / 业主令②③;
 * UNBIHEXIUM_V1 D5/业主令⑥:类型/常量/函数名与 Rust 侧对齐 —— Rust 类型
 * `CredentialAcquisition`、闭集 `CREDENTIAL_ACQUISITION_KINDS`、wire 键
 * `credential_acquisition`,旧 `CredentialMethod*` 名退役)。
 *
 * 为什么单独成模块:提交方式要在两个界面呈现(用户 `/credentials` / 管理
 * `ProviderCredentialsPanel`),且添加对话框的菜单也要求图标 —— 旧形态各写一份
 * `pasteKindLabel`(只有文案、零图标),新增一种方式就静默缺图。
 *
 * 本模块把「闭集值 → 图标 + 词条」收敛成 `Record<CredentialAcquisition, …>`:
 * 新增闭集值时**编译失败**(而不是运行期静默),三向闭集由
 * `enum_closure.mjs` 常驻守。
 */
import type { IconNode } from 'lucide'
import {
  ClipboardPaste,
  Cookie,
  Globe,
  KeyRound,
  MonitorSmartphone,
  QrCode,
  ShieldCheck,
  Smartphone,
  UserRound,
} from 'lucide'
import { t, type MessageKey } from '@/locales'
import { EMPTY_VALUE } from '@/lib/format'

/** 后端 `CREDENTIAL_ACQUISITION_KINDS` 十值闭集(DUBNIUM D9 令⑭:token 独立;NIHONIUM D2:+oauth_direct_token)。 */
export const CREDENTIAL_ACQUISITION_KINDS = [
  'api_key',
  'token',
  'account_password',
  'oauth_authorization_code',
  'oauth_device_code',
  'oauth_qr',
  'oauth_sms',
  'oauth_direct_token',
  'captcha_gated',
  'cookie',
] as const

export type CredentialAcquisition = (typeof CREDENTIAL_ACQUISITION_KINDS)[number]

export interface CredentialAcquisitionVisual {
  icon: IconNode
  labelKey: MessageKey
}

/** 闭集 → 呈现(**穷尽**;缺一项即编译失败)。 */
const VISUALS: Record<CredentialAcquisition, CredentialAcquisitionVisual> = {
  api_key: { icon: KeyRound, labelKey: 'provider.methodApiKey' },
  token: { icon: KeyRound, labelKey: 'provider.methodToken' },
  account_password: { icon: UserRound, labelKey: 'provider.methodAccountPassword' },
  oauth_authorization_code: { icon: Globe, labelKey: 'provider.methodOauth' },
  oauth_device_code: { icon: MonitorSmartphone, labelKey: 'provider.methodOauthDeviceCode' },
  oauth_qr: { icon: QrCode, labelKey: 'provider.methodOauthQr' },
  oauth_sms: { icon: Smartphone, labelKey: 'provider.methodOauthSms' },
  oauth_direct_token: { icon: ClipboardPaste, labelKey: 'provider.methodOauthDirectToken' },
  captcha_gated: { icon: ShieldCheck, labelKey: 'provider.methodCaptchaGated' },
  cookie: { icon: Cookie, labelKey: 'provider.methodCookie' },
}

/** 历史/别名值(不做闭集扩面,只做呈现兼容)。DUBNIUM D9:token 已独立闭集,别名退役。 */
const ALIASES: Record<string, CredentialAcquisition> = {
  oauth: 'oauth_authorization_code',
}

/** 总函数:闭集命中返回呈现;未知值 = null(调用方渲染空值占位)。
 *  UNBITRIUM_V1 D4(业主令⑤):「其他」兜底类型退役 —— 类型闭集内不造新词,
 *  未知值不是一种提交方式(迁移 158 已回填历史值;写路径 API 侧闭集校验)。 */
export function credentialAcquisitionVisual(kind: string): CredentialAcquisitionVisual | null {
  const key = (ALIASES[kind] ?? kind) as CredentialAcquisition
  return VISUALS[key] ?? null
}

/** 文案单源(闭集命中;未知值 = 空值占位「—」,禁造「其他」类型)。 */
export function credentialAcquisitionLabel(kind: string): string {
  const v = credentialAcquisitionVisual(kind)
  return v ? t(v.labelKey) : EMPTY_VALUE
}
