/**
 * 客户端标签投影(ZIRCONIUM_V1 D1 / 不变量 V210 升格):归一目录的**唯一声明位
 * 在服务端**(`hermes_router_shared::client::ClientKey` 编译期闭集),wire 出参
 * (分组 `name` / `call_logs.client_key`)即闭集键 —— 本文件只做
 * 「键 → 展示名」投影,**零识别规则**(旧前端正则表随原串分组契约一并退役,
 * 禁第二实现回潮)。键集与五语标签的对账由 `clientName.spec.ts` 吃 Rust 单源。
 *
 * **OPAL_V1 D11(第四十三次业主后令⑪)起,排行榜客户端维行名/行色改由
 * 注册表服务端直出**(白名单 `display_name` / `color`,写后热重建)—— 新内置
 * 键无需再补五语标签;本文件保留的职责 = 哨兵键(other/unknown)与用量面
 * 闭集键的 i18n 投影(旧 `CLIENT_WHITELIST_COLORS` 占位钩子已物理删除,
 * 色权交 `AnalyticsRankRow.color` 行级字段)。
 *
 * 未收录键回落 `clients.other`(其它),空键回落 `clients.unknown`(未知)
 * —— 与后端 `classify` 的两兜底值同构,新增键先落 Rust 目录再补五语标签。
 */
import { hasMsg, t, type MessageKey } from '@/locales'

/** 客户端标签(wire 闭集键 → i18n 展示名;未收录/空值安全回落,禁裸键直穿) */
export function clientLabelOf(key: string | null | undefined): string {
  const k = key?.trim() ?? ''
  if (!k) return t('clients.unknown')
  // 闭集键真值源在 Rust(标题注释);`clients.*` 域为在册拼键域
  // (dynamic-key-domains.ts),`hasMsg` 守卫即运行期存在性闸,守卫后强转
  // 与 vendorLabels/OAuthProviderEditPage 同式(CHROMA D6 判例)。
  return hasMsg(`clients.${k}`) ? t(`clients.${k}` as MessageKey) : t('clients.other')
}
