/**
 * 语种清单纯常量(**零运行时依赖**:不引 vue / 不引 vue-i18n / 不碰 localStorage)。
 *
 * 存在理由 = V63「语种数量不得硬编码」要能被**运行期之外**的消费面复用:
 * e2e 矩阵与任何 node 侧脚本都要吃同一份清单,而 `./index.ts` 在 node 里不可 import
 * (它挂 vue-i18n 与 DOM)。加第六语只改这一处 ⇒ `Lang` 联合、`ALL_LANGS`、
 * `<html lang>` / `Accept-Language` 映射同时随动;漏改由两侧的规模断言判红。
 */
export const LANGS = ['zh', 'en', 'ja', 'ko', 'pt'] as const

export type Lang = (typeof LANGS)[number]

/** 语种全集唯一出口(界面选项、测试面、e2e 面都从这里取,禁各写一份清单)。 */
export const ALL_LANGS: readonly Lang[] = LANGS

/** 语种 → BCP-47 标签唯一映射(`<html lang>` / `Accept-Language` / **数值制式** 共用)。
 *
 * **地区位是有实测支撑的取舍,不是风格**:NU-01 落地时用一次性探针量过 Node(ICU 78.3)
 * 与 Chromium(153)的 `Intl` 输出 —— 两者逐项相同(所以「跨引擎漂」这个猜想被否证),
 * 而**加不加地区**对 `pt` 是实打实的两种语言习惯:`pt` → `US$ 25,00 / 1.234.567,891`,
 * `pt-PT` → `25,00 US$ / 1 234 567,891`(台账原判与业主所见均是后者)⇒ `pt-PT` 承重,不得简化成 `pt`。
 * `zh-CN` 同理(历史既成,`<html lang>` 与邮件语种都按家族前缀匹配,加区不外溢)。
 * `en`/`ja`/`ko` 维持根标签:实测根与带区的货币符号与分组完全同形,加区是无收益的改动。 */
export const DOCUMENT_LANGS: Record<Lang, string> = {
  zh: 'zh-CN',
  en: 'en',
  ja: 'ja',
  ko: 'ko',
  pt: 'pt-PT',
}

export function isLang(v: unknown): v is Lang {
  return typeof v === 'string' && (LANGS as readonly string[]).includes(v)
}

/**
 * 浏览器语种嗅探唯一式(运行期与**首帧内联腿**共用同一条规则)。
 *
 * 首帧腿由 `vite.config.ts::firstFrameScript` 在构建期生成:语种清单与 `<html lang>`
 * 映射由本模块注入(禁第二份表),匹配规则就是下面这两行 —— 把它抄进内联串是
 * 刻意取舍:pre-paint 阶段没有 import 能力,而清单(HY-01 真正会漂移的部分)已单源。
 */
export function sniffLang(navigatorLanguage: string, fallback: Lang = 'en'): Lang {
  const nav = navigatorLanguage.toLowerCase()
  return ALL_LANGS.find(l => nav.startsWith(l)) ?? fallback
}

/** 语种 → BCP-47 标签唯一映射(`<html lang>` 与 `Accept-Language` 共用)。
 *  禁第二份表 —— 旧 `api/http.ts` 自写一份只映 en/zh,ja/ko 用户被冒充成 zh-CN,
 *  后端据此给日文/韩文用户发中文邮件(RHODIUM D14 附带清算)。 */
export function bcp47Of(l: Lang): string {
  return DOCUMENT_LANGS[l]
}
