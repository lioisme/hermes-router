import { bcp47Of, lang } from '@/locales'

/**
 * STACK_V1 NU-01:**数值展示的 locale 单源 = 当前语种**(V63 的五语派生同样适用)。
 *
 * 旧形态四条数值轨(金额 / 千分位 / 缩写 / 百分比)一律硬编码 `'en-US'` ⇒ 对 pt 用户输出
 * `1,234.50`(pt 的正确制式是 `1 234,50`,逗号是小数点、点是千分位)、`96.3%` 而非 `96,3%`
 * —— 同一屏上「译文 + 错制式数字」是本地化的最后一里缺失。
 * 币种与制式正交:`currency: 'USD'` 不动(计价本就是美元),变的只是分隔符与符号位置。
 *
 * 刻意不放 `@/locales` 本体:那是**文案**轨;数值制式属展示层,和 `lib/format.ts` 同层。
 */
export function numberLocale(): string {
  return bcp47Of(lang.value)
}

/** 列表连接的制式单源(NU-01 同律:分隔符随语种,禁硬编码 `'、'`/`', '`)。 */
export function listFormat(): Intl.ListFormat {
  return new Intl.ListFormat(bcp47Of(lang.value), { type: 'unit' })
}
