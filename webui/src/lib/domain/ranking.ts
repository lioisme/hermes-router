/**
 * 排行榜映射纯函数(TECHNETIUM_V1 D3 立面 + YTTRIUM_V1 D3 重构;XENON_V1 D2 语义分维)。
 *
 * 口径全部由服务端直出(`/api/v1/analytics/rankings`:名次序、榜长、两级占比、
 * 区间全量、metric 口径),本模块只做「wire → 绘制」的**形状映射**,禁排序、
 * 禁再算占比、禁再算差值(V223/V224/V252):
 *  * 值轴语义由**维**决定(`rankModeOf`,V251):模型榜 = 绝对量;厂商/客户端榜 =
 *    逐桶 100% 份额。份额轨的 0..1 → 0..100 换算唯一住址 = `pctOf`(全仓唯一
 *    一处 × 100);绝对轨直取 `total_tokens`/`calls` 原值,**零换算**;
 *  * 桶 → 柱行:每桶 = 前五段(rank 序)+ 「其余」段(恒末位);
 *  * 榜行标签:厂商维 = 服务端目录权威名直出(YTTRIUM_V1 D2/V226 扩面 ——
 *    键 = `shared::modelvendor` 闭集 = lobe 池基名,前端零词典);客户端维吃
 *    服务端直出的注册表 display_name(OPAL_V1 D11,DB ∪ 内置;缺名回落
 *    `clientLabelOf` i18n);模型维服务端名直出 —— 禁技术标识直穿。
 *    **NICKEL_V1 D2**:哨兵键(未收录/无锚)在服务端已归并为 `other` 且被前五过滤
 *    剔出(两维同规)→ 本层不再需要哨兵投影(旧哨兵投影函数已物理删除);
 *    尾段唯一文案 = `othersLabelOf()`(业主令②:前五 + 其它共六个);
 *  * 图标键:厂商维 = 闭集键直取池文件;客户端维 = `CLIENT_ICON_KEYS` 闭集
 *    映射(未登记 = undefined = 不渲染,V238 兜底纪律:仅模型厂商维可回落);
 *  * 轴标紧凑化:`compactBucketLabel` 把服务端权威桶标折算成轴词表
 *    (hour → `HH:mm`,day → `M/D`,month 原样)—— 权威串仍随 sr 文本轨下发。
 */
import { clientLabelOf } from '@/lib/domain/clientName'
import { adaptiveScale, percentScale, type AxisScale } from '@/lib/chart'
import { brandAssetColor } from '@/lib/brandAssets'
import { deriveColorOf } from '@/lib/deriveColor'
import { t } from '@/locales'
import type { AnalyticsRankBoard, AnalyticsGranularity, AnalyticsRankMetric } from '@/api'
import type { SeriesBarDatum } from '@/components/app/BarChart.vue'

/** 其余段的稳定键(wire 侧;与客户端闭集兜底键 `other` 分义,V224 同律) */
export const REST_KEY = '__rest__'

/**
 * 值轴语义(XENON_V1 D2/V251,业主第四十次后令②⑨):**维决定语义** ——
 *  * 模型榜 = `absolute`:纵轴 = 该时段该口径的**绝对量**(业主令⑨「纵轴是 Token
 *    数值,为了展示模型的热门情况」);分段值直取服务端 `total_tokens`/`calls`
 *    原值(**零换算、零差值**,V223/V224);
 *  * 厂商榜 / 客户端榜 = `share`:逐桶 100% 满高堆叠 —— 每根柱 = 该时段的市场
 *    份额,柱柱等高等价、互不影响(业主令②「每个柱都是独立的」)。
 * 维 → 语义的映射住这里(唯一分支点),调用方禁再判 dim 拼第二份。
 */
export type BoardMode = 'share' | 'absolute'

export function rankModeOf(dim: AnalyticsRankBoard['dim']): BoardMode {
  return dim === 'model' ? 'absolute' : 'share'
}

/** 0..1 份额 → 0..100 绘制单位(percentScale 钉域的唯一换算点;V224) */
export function pctOf(share: number): number {
  return Math.max(0, Math.min(100, share * 100))
}

/**
 * 客户端键 → lobe 池基名闭集映射(YTTRIUM_V1 D2.4):仅登记**键名异形**的键
 * (同名键如 codex/cursor/cline 等恒等命中,不进本表);未登记 = undefined =
 * 不渲染图标(禁兜底,V238)。命中与否由 `brandAssetUrl` 裁定,本表只承担
 * 「键名不同形」的翻译(claude-code → claudecode)。
 */
const CLIENT_ICON_KEYS: Record<string, string> = {
  // **PLUMBUM_V1 D1(第七十一次业主令⑩)之后本表恒空** —— 客户端识别值域已改建到
  // lobe「应用」列表,键名与池基名**逐字同形**(claudecode/roocode/geminicli/
  // kilocode/openwebui 由服务端直接产出),这里的 5 条异形翻译随之失去存在理由。
  // 保留空表 = 保留「唯一映射位」的形状,避免日后又长出一处就地翻译。
}

/** 榜维 → 展示标签投影(dim 是本函数唯一分支键;禁按组名分支)。
 *  厂商维 `name` = 服务端目录权威展示名(`other`/`unknown` 哨兵键原样,
 *  由 i18n 投影层消费);模型维服务端名;客户端维 = 注册表 display_name
 *  服务端直出(OPAL_V1 D11;分类值域闭集 ⇒ 非哨兵键必已注册),双哨兵键
 *  回落 `clientLabelOf` 五语名。 */
export function rankLabelOf(dim: AnalyticsRankBoard['dim'], name: string | null, key: string | null): string {
  if (dim === 'client') {
    // OPAL D11:注册表 `display_name` 服务端直出;缺名 = 闭集键 i18n 投影(客户端维的
    // 哨兵键已在服务端归并进 `other` 并经前五过滤剔出,NICKEL D2/V332-333)
    return name || clientLabelOf(key)
  }
  return name || ''
}

/**
 * 末段唯一文案(NICKEL_V1 D2 / 业主要令②:「仅展示前五和其它共六个」)。
 *
 * 旧形态三名并存的同义尾段(「其余」+ 哨兵投影「其他厂商/未知厂商」+ 客户端侧
 * 「其他客户端/未知客户端」)整体退役:后端两维同规归并哨兵(V332),前五恒不含
 * 哨兵(V333)⇒ 榜面段集 = 前五 + 本函数给出的**唯一一枚**尾段。
 * 消费方(柱段名 + sr 等值轨 + tooltip 行)同吃本函数 —— 两处各写一遍 = 文案分叉成因。
 */
export function othersLabelOf(): string {
  return t('ranking.others')
}

/**
 * 尾段是否有量(COBALT_V1 D2 / 业主要令②):**仅当 `rest` 有量**(`calls>0 ∨
 * total_tokens>0)才追加尾段「其它」—— 否则段数 < 6,不得出现空「其它」段。
 *
 * 前五恒不含哨兵(服务端单一实现 V342);当前五已覆盖全部有量组时 `rest` 恒 0,
 * 无条件追加会造出零值尾段(榜面「5 段 + 空其它」)。三个消费面(柱段名 / 色板 /
 * sr 等值轨)同吃本判据 —— 三处各写一遍 = 段数错位成因。
 */
export function hasTailOf(board: AnalyticsRankBoard): boolean {
  return board.rest.calls > 0 || board.rest.total_tokens > 0
}

/**
 * 榜色单源(OPAL_V1 D9,第四十三次业主后令⑨;AC-09):逐段柱色 + 图外色点行
 * 同吃本表(调用方 `series-colors` 与 tooltip 色点两侧各写一遍 = 旧「图例色 ≠
 * 柱色」病灶,见 MOLYBDENUM D16 教训)。
 *
 * 色序语义(禁回落趋势图那套「序号取模色板」—— 色随**键**不随排序位,
 * 刷新/切档不变色;臂 OP-09):
 *  * 模型 / 厂商维:厂商色 = `brandAssetColor(vendor_key) ?? deriveColorOf(vendor_key)`;
 *    模型维的 vendor_key = 服务端 `classify(vm.name)` 呈现投影(rank 行内);
 *    厂商维键即 key;哨兵键(不可分类 → `other`/`unknown`)两端皆 null ⇒ 中性 `--muted`;
 *  * 客户端维:行级 `color` = 白名单登记色(服务端直出,OPAL_V1 D11;管理可改,
 *    写后热重建)?? `deriveColorOf(client_key)`;缺省(未登记色)= 派生色;
 *    哨兵键同 → 中性;
 *  * 「其余」段恒 `--muted`(不变,V224 同律)。
 */
export function seriesColorsOf(board: AnalyticsRankBoard): string[] {
  const dim = board.dim
  const out = board.rank.map((r) => {
    const key = r.key ?? r.name ?? ''
    if (dim === 'client') {
      return r.color ?? deriveColorOf(key)?.light ?? 'var(--muted)'
    }
    // 模型/厂商维:柱色 = 厂商色;模型维缺 vendor_key(旧夹具)= 按键派生(仍确定性);
    // 厂商维键 = 事实(vendor_model_id)⇒ 品牌色取实时匹配的规则 slug(icon_key)。
    const vendorKey =
      dim === 'model' ? (r.vendor_key ?? key) : dim === 'model_vendor' ? (r.icon_key ?? key) : key
    return brandAssetColor(vendorKey) ?? deriveColorOf(vendorKey)?.light ?? 'var(--muted)'
  })
  // COBALT D2:尾段无量 ⇒ 色板同步不追加(与 boardParts/seriesNames 段数同源)
  if (hasTailOf(board)) out.push('var(--muted)')
  return out
}

/**
 * 榜维 → 图标资产键(厂商 = 闭集键 = 池基名;客户端 = 闭集映射 + **同名键恒等回落**;
 * 模型无图标)。
 *
 * COBALT_V1 D5(令⑤):客户端维旧形态只查 `CLIENT_ICON_KEYS`,**同名键**
 * (codex/cursor/cline/zcode… —— 键名与池基名同形,本就不进映射表)一律返回
 * `undefined` ⇒ 榜面段图标静默缺失。现改为**恒等回落**(`CLIENT_ICON_KEYS[k] ?? k`):
 * 异形键走映射(claude-code → claudecode),同名键原样交给池判定
 * (`BrandIcon` 未命中即不渲染,零兜底,与 V238 同律)。
 */
export function rankIconKeyOf(
  dim: AnalyticsRankBoard['dim'],
  key: string | null,
  iconKey?: string | null,
): string | undefined {
  // WO-150 T4(业主令①):客户端/厂商维的键已改为事实(UA 原串 / vendor_model_id),
  // 图标 = 服务端对事实实时匹配出的规则 slug(`icon_key`)优先;旧键直查恒等回落保留
  // (模型维与旧夹具兼容)。
  if (iconKey) return iconKey
  if (dim === 'model_vendor') return key ?? undefined
  if (dim === 'client') {
    const k = key ?? ''
    return k ? (CLIENT_ICON_KEYS[k] ?? k) : undefined
  }
  return undefined
}

/**
 * 服务端权威桶标 → 轴紧凑词表(YTTRIUM_V1 D3.3;两套时间词表并存 = R-08 病灶,
 * 本函数是唯一折算点)。hour `MM-DD HH:00` → `HH:mm`;day/week `YYYY-MM-DD` →
 * `M/D`;month `YYYY-MM` 原样(本就紧凑)。不合形的串原样返回(不猜)。
 */
export function compactBucketLabel(label: string, gran: AnalyticsGranularity): string {
  if (gran === 'hour') {
    const m = /^\d{2}-\d{2} (\d{2}:\d{2})$/.exec(label)
    return m ? m[1]! : label
  }
  if (gran === 'day' || gran === 'week') {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(label)
    if (!m) return label
    const month = Number(m[2])
    const d = Number(m[3])
    return `${month}/${d}`
  }
  return label
}

/**
 * 桶集 → 柱行(X = 桶标签,值 = 该维语义下的分段值,序 = rank 序 + 其余末位)。
 * 段名列表与行值同源同序 ⇒ 色板/图例不可能错位(排名字段来自服务端,非本地)。
 * 行标签 = 紧凑轴词(`pickAxisTicks` 的字符宽度预算吃它);权威桶标经
 * `srRows` 文本轨下发。
 *
 * `metric` 只对 `absolute` 维(模型榜)生效 —— 它决定绝对量的口径(Token / 调用量);
 * `share` 维吃服务端 `bucket_share`(与 metric 无关:份额的分母已由服务端按口径
 * 算好,前端零自算)。
 */
export function boardRows(
  board: AnalyticsRankBoard,
  gran: AnalyticsGranularity = 'day',
  metric: AnalyticsRankMetric = 'calls',
): { rows: SeriesBarDatum[], seriesNames: string[], seriesKeys: string[], mode: BoardMode } {
  // 实现下沉到 boardParts(THALLIUM D2.1:恒显胶囊要吃同一份段集,禁两处映射);
  // 本签名维持既有调用方零改动。
  return boardParts(board, gran, metric)
}

/** 绝对量取值器(维语义为 absolute 时唯一入口;原值恒并出 ⇒ 零派生算术;
 *  UNBIHEXIUM_V1 D4:users = 该段去重使用人数) */
function absoluteOf(
  seg: { calls: number, total_tokens: number, users?: number },
  metric: AnalyticsRankMetric,
): number {
  if (metric === 'users') return seg.users ?? 0
  return metric === 'tokens' ? seg.total_tokens : seg.calls
}

/** 榜 → 绘制全量形状(行/名/键/模式四元同源同序 ⇒ 色板不可能错位) */
export function boardParts(
  board: AnalyticsRankBoard,
  gran: AnalyticsGranularity = 'day',
  metric: AnalyticsRankMetric = 'calls',
): { rows: SeriesBarDatum[], seriesNames: string[], seriesKeys: string[], mode: BoardMode, empties: boolean[] } {
  const dim = board.dim
  const mode = rankModeOf(dim)
  const seriesKeys = board.rank.map(r => r.key ?? r.name ?? '')
  const seriesNames = board.rank.map((r) => {
    // 行名 = 服务端权威名(厂商维目录名 / 客户端注册表名 / 模型维服务端名);
    // 哨兵键不可能出现在 `rank`(后端已剔,纯函数层同判)⇒ 本层零二次投影(NICKEL D2)
    return rankLabelOf(dim, r.name, r.key)
  })
  const rows: SeriesBarDatum[] = board.buckets.map((b) => {
    const byKey = new Map(b.segments.map(s => [s.key ?? s.name ?? '', s]))
    const values = seriesKeys.map((k) => {
      const seg = byKey.get(k)
      if (!seg) return 0
      return mode === 'absolute' ? absoluteOf(seg, metric) : pctOf(seg.bucket_share)
    })
    // 「其余」段:绝对模式取服务端 `rest.calls/total_tokens`(非相减 —— 差值算术
    // 也是自算,V252);份额模式取 `rest.bucket_share`。COBALT D2:`rest` 无量则
    // **不追加尾段**(零值尾段 = 榜面空「其它」段,业主令②禁)。
    if (hasTailOf(board)) {
      values.push(mode === 'absolute' ? absoluteOf(b.rest, metric) : pctOf(b.rest.bucket_share))
    }
    return { label: compactBucketLabel(b.label, gran), values }
  })
  // SILICON_V1 D3/V275:零量桶标记**服务端直出**(`empty`,口径全量为 0),
  // 呈现层只做透传 —— 禁由 `Σ 段 == 0` 本地反推(那是自算,V223 同律)。
  const empties = board.buckets.map(b => b.empty === true)
  return { rows, seriesNames, seriesKeys, mode, empties }
}

/**
 * 值轴域(维语义单源,V251):`share` 维 = 百分比钉域(比率语义 = DESIGN 在册的
 * 唯一合法钉域例外);`absolute` 维 = `adaptiveScale(0, 逐桶堆叠峰值)`
 * (TOPAZ_V1 D8 起吃自适应轨;堆叠柱**必须** 0 基 ⇒ min 恒 0,自适应退化回
 * 0 基 nice 上界,行为与旧 `linearScale` 逐字节一致 —— 禁写死上限)。
 */
export function boardScaleFor(dim: AnalyticsRankBoard['dim'], rows: SeriesBarDatum[]): AxisScale {
  if (rankModeOf(dim) === 'share') return percentScale()
  const peak = rows.reduce(
    (m, r) => Math.max(m, (r.values ?? []).reduce((a, b) => a + b, 0)),
    0,
  )
  return adaptiveScale(0, peak)
}

/** 榜行(等值文本轨)统一形态(WCAG 1.1.1;V228′:sr-only 表承载) */
export interface RankRowView {
  key: string
  label: string
  iconKey: string | undefined
  calls: number
  tokens: number
  /** 0..1(呈现层经 formatPercent 消费) */
  share: number
}

/** 榜 → 文本轨行(rank 服务端序;禁本地重排) */
export function rankRows(board: AnalyticsRankBoard): RankRowView[] {
  return board.rank.map((r) => {
    const key = r.key ?? r.name ?? ''
    return {
      key,
      label: rankLabelOf(board.dim, r.name, r.key),
      iconKey: rankIconKeyOf(board.dim, r.key),
      calls: r.calls,
      tokens: r.total_tokens,
      share: r.share,
    }
  })
}

/**
 * 文本轨**全量**行(名次行 + 末段行)——
 * NICKEL_V1 D2(V333,WCAG 1.1.1 等价完整):图面段数 == sr 等值表行数。
 * 旧形态只出名次行(5 行)而图面有 6 段 ⇒ 末段在无图形通道上不可达(等价性缺口)。
 * 末段值取服务端 `rest`(零自算;`share` = 1 − Σ 前五)。
 */
export function rankRowsWithTail(board: AnalyticsRankBoard, tailLabel: string): RankRowView[] {
  const rows = rankRows(board)
  // COBALT D2:尾段无量则不追加 —— sr 等值轨段数 == 图面段数(无量时二者同为 5)
  if (!hasTailOf(board)) return rows
  return [
    ...rows,
    {
      key: REST_KEY,
      label: tailLabel,
      iconKey: undefined,
      calls: board.rest.calls,
      tokens: board.rest.total_tokens,
      share: board.rest.share,
    },
  ]
}
