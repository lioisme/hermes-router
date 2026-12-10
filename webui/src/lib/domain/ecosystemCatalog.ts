/**
 * 生态图鉴投影(XENON_V1 D8,第四十次业主后令④;SILICON_V1 D6a 正名)。
 *
 * 数据源 = 构建期素材目录 `brandAssets.gen.ts`(V254/V255:图标/字标/徽记/色/元数据
 * 四轨单源,由 `scripts/webui_sprite.mjs` 从 lobe 池 + React 包机械派生,`--check` 钉死)。
 * 正名(N-04 → SILICON D6a):文件名 = `ecosystemCatalog.ts`(生态图鉴投影)。
 * 改名理由:本池含 `Provider`/`Model`/`Application` **三类**,名之「模型厂商」以偏概全,
 * 且与归因维 `model_vendor`(谁训练了模型)同词不同指 —— 一名一义(`docs/TERMS.md` §18)。
 * 本模块只做**形状投影与筛选**:禁排序规则第二份、禁色值再加工、禁补默认值
 * (缺 = null = 不渲染,禁占位方块 V247)。
 *
 * 与后端归因闭集(`shared::modelvendor`,81 键)的关系:**素材词汇表 ⊃ 归因词汇表**。
 * 图鉴列的是 lobe 池全量 355 个 AI 项目(上游作者/平台/应用三类的完整生态),归因闭集只管
 * 「谁训练了模型」这一子集;两者不互相约束 —— 图鉴是素材面,榜行是口径面。
 */
import { BRAND_ASSETS } from '../brandAssets.gen'
import { POOL_KEYS } from '../poolKeys.gen'

/** 上游分类闭集(mdx frontmatter `category`;未登记值原样透传,不猜) */
export const VENDOR_CATEGORIES = ['Provider', 'Model', 'Application'] as const
export type VendorCategory = typeof VENDOR_CATEGORIES[number]

export interface VendorCatalogEntry {
  /** 池基名(= 主 sprite 的 symbol id) */
  key: string
  /** 权威名(mdx title;缺 = 回落键) */
  title: string
  /** 官网(mdx description;缺 = null = 不渲染链接) */
  officialUrl: string | null
  /** 上游分类;缺 = null */
  category: string | null
  /** 图标档位(color = 上游品牌色素材自带配色;mono = currentColor 素材) */
  tier: 'color' | 'mono'
  /** 品牌主色(#RRGGBB;null = 无效色 #000/#FFFFFF 或未收录,V246) */
  color: string | null
  /** 字标变体 symbol id(缺 = null = 不渲染) */
  wordmark: string | null
  /** 中文横标变体 symbol id(zh 语种优先) */
  cnWordmark: string | null
  /** 徽记变体 symbol id */
  emblem: string | null
  /** 型号线色(纯色值;上游多数为渐变 ⇒ 已排除,见产线注) */
  lineColors: Array<{ name: string, color: string }>
}

/** symbol id 构造(命名空间单源 = 产线 V261;有变体位才给 id,禁空方块) */
const symbolOf = (ns: string, key: string, present: boolean): string | null =>
  present ? `${ns}:${key}` : null

/** 全量目录(序 = 权威名 NOCASE,再键 —— 与全站列表名称序同律,R8)。
 *
 * UNTRIENNIUM_V1 令⑦(2026-11-20):生态图鉴**仅投影 lobe 通道**(AI 生态位)——
 * dashboard-icons 通道键(通用品牌池独占键,如社交通信/代码托管/云平台类)
 * 不入图鉴、不与 lobe 池混淆;通道标记 = 产线 `webui_sprite.mjs` 写入的
 * `channel` 字段(单一事实源)。 */
export function ecosystemCatalog(): VendorCatalogEntry[] {
  return Object.entries(BRAND_ASSETS)
    // UNHEXTRIUM W2(令②):仅「lobehub 集成的 AI 项目」—— lobe 通道 + 有项目元数据
    // (title/category 非空);派生字形键/无元数据素材键不是项目,一律不入图鉴。
    .filter(([, a]) => a.channel === 'lobe' && a.title !== null && a.category !== null)
    .map(([key, a]) => ({
      key,
      title: a.title ?? key,
      officialUrl: a.url,
      category: a.category,
      tier: POOL_KEYS[key] ?? 'mono',
      color: a.color,
      wordmark: symbolOf('t', key, a.text),
      cnWordmark: symbolOf('c', key, a.textCn),
      emblem: symbolOf('b', key, a.brand),
      lineColors: a.lineColors
        ? Object.entries(a.lineColors).map(([name, color]) => ({ name, color }))
        : [],
    }))
    .sort((x, y) => x.title.localeCompare(y.title) || x.key.localeCompare(y.key))
}

/** 筛选:关键词(权威名/池键,大小写不敏感)+ 分类(空 = 全部) */
export function filterVendorCatalog(
  entries: VendorCatalogEntry[],
  query: string,
  category: VendorCategory | '',
): VendorCatalogEntry[] {
  const q = query.trim().toLowerCase()
  return entries.filter((e) => {
    if (category && e.category !== category) return false
    if (!q) return true
    return e.title.toLowerCase().includes(q) || e.key.includes(q)
  })
}

/** 官网链接的展示串(host;非法 URL = null ⇒ 调用方不渲染链接) */
export function officialHost(url: string | null | undefined): string | null {
  if (!url) return null
  try {
    return new URL(url).host
  } catch {
    return null
  }
}
