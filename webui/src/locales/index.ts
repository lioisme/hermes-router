import { createI18n } from 'vue-i18n'
import type { JsonPaths } from '@intlify/core-base'
import { computed } from 'vue'
import zh from './zh'
import { notePreferenceWriteFailure } from '@/lib/diagnostics'
import { STORAGE_KEYS, localGet, localSet } from '@/lib/storage'

// ============================================================================
// STACK_V1 IC-02(宪法④「国际化须符合 Vue3 规范」):运行时引擎 = **vue-i18n**。
//
// 旧形态自研了官方已有的三件事(`flatten` ≡ 官方默认 dot-path 解析、
// 自研键联合 ≡ 官方 `JsonPaths`、单正则插值 ≡ 官方 named 插值),
// 代价是永久缺复数(IC-01)、缺可配回退链(IC-04)、缺按需加载(IC-03)。
// `EXCEPTIONS.md` R-1 登记的「vue-i18n 要求 json/yaml 资源 + 插件构建,与本仓
// `.ts` 词典形态不匹配」经基线核证为**事实错误** —— `createI18n({ messages })`
// 与 `setLocaleMessage` 直接吃 TS 对象字面量,五份 `.ts` 词典原样喂入。
//
// 编译期键门禁没有丢,改由官方类型承接:`DefineLocaleMessage` 增强 ⇒ `t()` 的键
// 被约束成词典 dot-path 联合(`MessageKey` = `JsonPaths<Dict>`)。
//
// 对外出口与旧实现**逐字同名**(t / lang / setLang / onLangChange / bcp47Of /
// ALL_LANGS / dictKeys / hasMsg / providerLabel)⇒ 1 811 处调用点零改动。
// HARMONY_V1 D4 四语种;RHODIUM_V1 D14(业主要求⑮)增第五语 pt;
// 语种数量**不得硬编码**(判据一律从 ALL_LANGS 派生 = V63)。
// ============================================================================

// 语种清单与 BCP-47 映射的唯一声明位在 `./langs`(零运行时依赖模块 ⇒ e2e 与 node 侧
// 脚本可同源消费);本文件只做**再导出**,禁在此重抄清单(V63 / IC-05)。
export { ALL_LANGS, DOCUMENT_LANGS, bcp47Of, isLang, sniffLang } from './langs'
export type { Lang } from './langs'
import { DOCUMENT_LANGS, isLang, sniffLang } from './langs'
import type { Lang } from './langs'

/** 词典结构(叶子一律 string):`typeof zh` 的字面量值只用于**派生键**,
 *  不能当作五语共同的结构类型(en 的 `Loading…` 不是 zh 的 `加载中…`)。 */
type Deepen<T> = { [K in keyof T]: T[K] extends Record<string, unknown> ? Deepen<T[K]> : string }
type Dict = Deepen<typeof zh>

declare module 'vue-i18n' {
  // 官方类型化词条入口(`vue-i18n/docs/guide/advanced/typescript.md`)。
  // zh 为基准源 ⇒ 键集对等仍由 `i18n.spec` 运行时门禁保障(口径不变)。
  export interface DefineLocaleMessage extends Dict {}
}

/** 键联合 = 官方 dot-path 工具对 zh 词典结构的派生(取代自研同型工具类型)。 */
export type MessageKey = JsonPaths<Dict>

/**
 * IC-03(按需加载)的**装载策略与理由**统一写在下文 `LAZY` 表前(单一口径,不在此复述)。
 */
/**
 * 语种持久化 = **独立单值键** `hermes-router:lang`(STACK_V1 DM-03)。
 *
 * 旧形态把它塞在 UI 偏好那个 JSON 键里,而首帧内联腿要读它就得再解析一遍
 * 同一 JSON ⇒ 同一键两份解析实现(仅靠注释互指)。拆行后内联腿与运行期读同一行,
 * 零解析共享。代价如实登记:升级后首个访问会回落到一次浏览器嗅探(语种设置需重选),
 * 不设迁移垫片(本仓零兼容纪律;误判成本 = 一次设置,而垫片 = 第二份解析的借口)。
 */
function readPersistedLang(): Lang {
  try {
    const raw = localGet(STORAGE_KEYS.lang)
    if (isLang(raw)) return raw
  }
  catch { /* ignore */ }
  return sniffLang(navigator.language ?? '')
}

function persistLang(l: Lang) {
  // V120(NIOBIUM D3):语种位写不进 = 首帧内联腿读上次值 ⇒ 界面随引擎换了语言而
  // `<html lang>` 停在旧语。策略仍是不抛(HS-08),但留一条可回发现场。
  if (!localSet(STORAGE_KEYS.lang, l))
    notePreferenceWriteFailure(STORAGE_KEYS.lang)
}

const INITIAL_LANG = readPersistedLang()

function applyDocumentLang(l: Lang) {
  document.documentElement.lang = DOCUMENT_LANGS[l]
}

/**
 * IC-03(按需加载)**已落地**（STACK_V1 §10.58，2026-09-26）。
 *
 * 当初缓做的理由是真的，但不是无解：**「四语动态 import ⇒ 挂载先行 ⇒ 非中文用户首帧
 * 落回退链 = 日文账号先看到中文」**。病根在**顺序**（挂载先于装载），不在"动态"本身 ——
 * 故本次把装载做成挂载的前置：`main.ts` 先 `await bootLocale()` 再 `app.mount()`，
 * 且装载在本模块求值时就发起（与入口其余部分的解析并行，不是排在挂载之后再开始取）。
 *
 * 与 CAESIUM D8 撤掉的那枚挂载闸的区别（别再把它当同一种东西撤掉）：D8 撤的是
 * **押在 API 往返上**的 `ensurePublicConfigLoaded(≤1500ms 竞速)` —— 未缓存时每次刷新
 * 都可能白屏 1.5s；本闸取的是**同源静态 chunk**（构建产物，浏览器可缓存、CDN 可预热），
 * 且 zh（缺省语种，也是键基准源）恒静态在场 = **绝大多数访问零额外等待**。
 *
 * 装载失败（离线/发布换指纹的窄竞态）⇒ **保持原语种并挂到全局诊断腿上**（QG-04），
 * 不静默切成半截语言；`loadLocale` 只缓存成功的 promise，失败可再取。
 */
/** 未装载语种的占位(见下方 createI18n 的 messages 注释) */
const EMPTY_DICT = {} as Dict

const LAZY: Record<Exclude<Lang, 'zh'>, () => Promise<Dict>> = {
  en: () => import('./en').then(m => m.default),
  ja: () => import('./ja').then(m => m.default),
  ko: () => import('./ko').then(m => m.default),
  pt: () => import('./pt').then(m => m.default),
}

/** 装载中的 promise 表（幂等 + 并发共享；失败即删，不留 poisoned promise） */
const loading = new Map<Lang, Promise<void>>()
/** **已就位**的语种。与「正在装载」分开记是必需的：把在途也算成就位，`setLang`
 *  就会在词典落地前翻 locale ⇒ 恰好复现本条要防的「闪一帧回退语」（本批自踩）。 */
const installed = new Set<Lang>(['zh'])

/** 装载某语种词典并交给官方 `setLocaleMessage`（zh 恒在场；重复调用零成本） */
export function loadLocale(l: Lang): Promise<void> {
  if (l === 'zh' || installed.has(l)) return Promise.resolve()
  const inflight = loading.get(l)
  if (inflight) return inflight
  const p = LAZY[l]()
    .then((dict) => {
      i18n.global.setLocaleMessage(l, dict)
      installed.add(l)
      loading.delete(l)
    })
    .catch((err: unknown) => {
      loading.delete(l)
      throw err
    })
  loading.set(l, p)
  return p
}

/** 该语种的词典是否**已在引擎里**（`setLang` 用它决定「同步翻 locale」还是「装载后翻」） */
export function isLocaleLoaded(l: Lang): boolean {
  return installed.has(l)
}

/** zh 恒静态（键基准源 + 回退链终点 + 缺省语种）；其余四语不进入口 chunk。 */
export const i18n = createI18n({
  legacy: false,
  locale: INITIAL_LANG,
  // IC-04:回退链显式可配。旧实现恒回落 zh ⇒ 英/葡用户看到中文。
  // 非中文语种先落英文(拉丁语系互读),再落 zh(基准源)。
  fallbackLocale: { en: ['zh'], ja: ['en', 'zh'], ko: ['en', 'zh'], pt: ['en', 'zh'], zh: [] },
  // 四个非基准语种先占**空位**:locale 联合因此仍是全集(否则 vue-i18n 会从 messages 的键
  // 反推出「只有 zh」并把 setLocale 收窄成 'zh' ⇒ 换语种在类型层就不合法),
  // 而运行期未装载 = 空集(`dictKeys` 早已按这个口径写)。装载完成后由官方
  // `setLocaleMessage` 覆盖,入口 chunk 里不含这四份数据(判据见 chunk_budget.mjs)。
  messages: { zh, en: EMPTY_DICT, ja: EMPTY_DICT, ko: EMPTY_DICT, pt: EMPTY_DICT },
})

/**
 * 首帧装载腿：**模块求值时就把该取的 chunk 发出去**（与入口其余部分的解析并行），
 * `main.ts` 只负责在 `app.mount()` 前 await 同一枚 promise。少了这层「早发起」，
 * 非中文用户要多付一次串行往返 —— 那才是 D8 撤掉的那类挂载闸的形状。
 */
const BOOT_LOCALE = loadLocale(INITIAL_LANG)

/** 挂载前必须 await 它：装载先于挂载 ⇒ 任何时刻屏幕上都不会出现回退语。 */
export function bootLocale(): Promise<void> {
  return BOOT_LOCALE
}

/**
 * 当前语种 = **vue-i18n 自己的 locale**(单一事实源)。
 * 旧形态自持一枚 `ref` 并在 `setLang` 里同步两处 ⇒ 任何绕过 `setLang` 的写入
 * 都会让两者漂移(取词随 A、界面随 B)。`createI18n` 的 `locale` 入参只收字面量
 * (`I18nOptions.locale: Locale`),故反向把引擎的 locale 包成本模块的可写出口。
 */
export const lang = computed<Lang>({
  get: () => i18n.global.locale.value as Lang,
  set: l => { i18n.global.locale.value = l },
})

applyDocumentLang(lang.value)

const { t: translate } = i18n.global

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  // CHROMA D6(V41):键必须是字符串。函数形态(动态取键器)须先在 `lib/pageTitle.ts`
  // 解引用 —— 类型上 `as MessageKey` 会中和值侧检查,故运行期兜一层开发期断言。
  if (import.meta.env.DEV && typeof key !== 'string') {
    throw new TypeError(`t(): 收到非字符串键 = 取键器未解引用? ${String(key).slice(0, 80)}`)
  }
  return translate(key, params as Record<string, unknown>)
}

function flatten(obj: unknown, prefix = '', out: string[] = []): string[] {
  for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
    const key = prefix ? `${prefix}.${k}` : k
    if (v !== null && typeof v === 'object') flatten(v, key, out)
    else out.push(key)
  }
  return out
}

/** 基准源键集(一次成集 ⇒ `hasMsg` O(1);旧实现每次错误映射走对象探测)。 */
const ZH_KEYS = new Set(flatten(zh))

/** 某语种**已装载**的扁平键集(未装载 = 空;键对等门禁静态吃五份词典源文件)。 */
export function dictKeys(l: Lang): string[] {
  const messages = i18n.global.getLocaleMessage(l) as Record<string, unknown>
  return Object.keys(messages).length ? flatten(messages).sort() : []
}

/**
 * 键存在性查询(STRATUM_V1 D11):供「后端稳定码 → `errCodes.<码>`」直查使用。
 * 判据以 **zh 基准源** 为准 —— 键对等门禁保证其余语种同源,缺料在 i18n.spec 即红,
 * 无需在运行期做多语探测。
 */
export function hasMsg(key: string): boolean {
  return ZH_KEYS.has(key)
}

/**
 * 平台展示名兜底(APEX_V1 D7):服务端声明元数据 `display_name` 为唯一展示源
 * (经公共配置域的 `oauthProviderLabel` 消费);本函数仅在快照未及/旧后端时以首字母大写
 * 兜底。旧「OAuth 平台名映射表」键组(键路径错位死键 + 平台具名)随
 * 要求⑦退役删除 —— N5 具名禁令面进一步收窄。
 */
export function providerLabel(id: string): string {
  return id.charAt(0).toUpperCase() + id.slice(1)
}

// HARMONY_V1 D4:语言切换监听(路由层订阅后即时刷新 document.title,
// 修复「停留当前页切换语言标题滞留旧语」)
type LangListener = () => void
const listeners: LangListener[] = []

export function onLangChange(fn: LangListener) {
  listeners.push(fn)
}

export function setLang(l: Lang): void {
  persistLang(l)
  // 词典已在引擎里 ⇒ 同步翻动；未装载 ⇒ **先装载再翻**。翻 locale = 全量重渲染,
  // 词典没就位就翻会闪一帧回退语(= 本条台账当初缓做的确切理由,如今由**顺序**解决)。
  // 装载失败的 promise 刻意不 catch:交给 main.ts 的 unhandledrejection 腿留现场
  // (本站「漏 catch 不可能化」的设计),且 locale 保持原值 = 不会切到半截语言。
  // 注:单测面在 `tests/setup.ts` 里一次性预装载五语 ⇒ 用例看到的 setLang 恒为同步支。
  if (isLocaleLoaded(l)) { applyLang(l); return }
  void loadLocale(l).then(() => { applyLang(l) })
}

function applyLang(l: Lang): void {
  lang.value = l
  applyDocumentLang(l)
  for (const fn of listeners) fn()
}
