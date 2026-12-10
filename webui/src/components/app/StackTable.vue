<script setup lang="ts">
/**
 * 堆叠表 = **官方 `ui/table` 的薄组合件**(STRATUM_V1 D13,业主要求⑪「禁止魔改基元」)。
 *
 * 旧形态把 `fixed` prop、列标签 MutationObserver 与 `@container` 堆叠呈现层全部
 * 写进注册表副本 `ui/table/Table.vue` ⇒ ①`shadcn add table` 重放即静默吞掉定制,
 * ②基元层不再是「上游那一份」(V26 纯净令违反),③业主看到的对齐/留白缺陷都发生在
 * 一份没人能对照官方文档读懂的文件里。
 *
 * 现分层:
 * - `ui/table/*` = 上游逐字节(仅 `TableCell` 的 R-9 登记式扩展);
 * - 本件 = 业务层扩展面(固定布局走官方 `class` 入参,堆叠呈现与列标签同步都在这一层);
 * - 差异对账 = `scripts/shadcn_diff.mjs`(门禁 ST-SRC-1,重放漂移即红)。
 *
 * 窄容器档(容器宽 < 46rem = `TABLE_STACK_MAX_PX`,见下方「断点必须字面量」注)=
 * 「标签 + 值」卡片:标签唯一来源仍是
 * **同列表头文本**(页面零手写第二份标签 ⇒ 表头改词自动随动,V20 语义保留);
 * 业主要求⑧:卡片档一律键名置左、值置右;要求⑨:操作列归位行首右上。
 * **BERKELIUM_V1 D3(令②)口径回正**:ERBIUM D8/D9「移动端键右值左」已被 THULIUM
 * 令⑥′(第六十七次业主二次令)整体作废并在线生效 —— 现态 = 全站「键左值右」缺省
 * (`kvSide=left`;`right` 仅留显式豁免位、零表在役),卡片档键轨 `::before` 左贴 +
 * 值轨右贴;表格宽档由 `>=46rem` 块改回全部左贴(R6 列头已命名)。三处语义分域见
 * `docs/DESIGN.md` IODINE D8 段;本件与 `KvRow` 是同一语义的两枚载体,都不可翻向。
 *
 * ## NEPTUNIUM_V1 D1(第七十四次业主令①②③) → FERRUM_V1 D1(第八十次业主令①)v3
 * → **ZINC_V1 D1(第八十一次业主令①)标准 v3.1**（ADR-ZN-01）
 *
 * 令② 逐字「无论什么语言…自动…**禁止对某个指标、表头定制**，表格完全是不关心具体的
 * 指标、内容的」。NEPTUNIUM 期曾用「单一吸收列吃全部富余」，审计 FR-01 取证该列在宽容器
 * 下巨 void（业主所报「模型↔思考强度」），FR-02 取证「声明宽 = 渲染目标」同样产 void
 * （「Token↔费用」）；FERRUM 立 v3（运行期内容水线 + δ 均摊），但 δ 把**间距变成容器宽的
 * 函数**（审计 ZN-01）⇒ 本批改判 v3.1：**间距 = 内容水线 + 单一最小间距**，均摊腿退役。
 *
 * 现：本件（**全站唯一表格宿主**）在既有 `syncColumns()` 的同一趟里
 *  1. 读本表**真实列头文本**（本来就为卡片档标签在读）+ 实测内边距/字体；
 *  2. **实测每列值墨宽**（FR-02 收口）：逐行走查已渲染行，按文本节点 Range +
 *     原子件盒取「内容右缘相对格内容左缘」的最大值（无名控件列跳过）；
 *  3. 交 `lib/colWidth.ts::planColumnWidths()`（纯函数、可单测）算出每列宽度：
 *     `max(列头墨宽, 值墨宽, 内容下界 56px) + 2×cellPadding + ε`，声明宽只压值侧
 *     （截断上界）；
 *  4. **富余零分配**（v3.1）：`R = max(0, 容器宽 − Σ基宽)` **全数**落**末列**
 *     （表尾留白带）；中间列宽度恒 = 基宽 ⇒ 相邻墨距恒 = `COL_GAP_MIN_PX`，
 *     以 `--col-w` 写到 th（**不是**类名 —— Tailwind 只扫完整字面量，动态类名不生成规则）。
 *
 * 于是：换语言即随动（表头文本变化本来就会触发同一枚 MutationObserver）；
 * 调用点只声明**截断上界**，组件完全不关心那一列是什么指标。
 * 结果级判据 = 新门禁 `scripts/validation/header_ink_matrix.mjs`（真载字体 × 五语 × 全站列头对）
 * + `scripts/validation/column_slack.mjs`（标准在册 + 渲染面零 px 目标）
 * + e2e `j19`（五语墨宽 + 模型↔推理强度 / Token↔费用 墨距探针）+ `m01`（逐表墨距区间）。
 */
import type { HTMLAttributes } from 'vue'
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { Table, TableCaption } from '@/components/ui/table'
// URANIUM_V1 D10(令⑪):统一空态/骨架槽的官方默认载体
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { Button } from '@/components/ui/button'
import {
  COL_WIDTH_EPSILON_PX,
  declaredWidthPx,
  planBaseTotalPx,
  planColumnWidths,
  type ColumnMeasureInput,
  type ColumnWidthPlan,
} from '@/lib/colWidth'
import { REQUEST_LEDGER_MIN_PX } from '@/lib/columns'
import { cn } from '@/lib/utils'
import { t } from '@/locales'

const showSecondary = ref(false)
const hasSecondary = ref(false)

const props = defineProps<{
  /** 作用在 `<table>` 上的类(官方 Table 的 `class` 入参,禁再自加 prop) */
  class?: HTMLAttributes['class']
  /**
   * 表的**可访问名**(AC-04)。仅在「同屏多张表」处必给:读屏进表时播报的是
   * `table, <名> · N 列`,不给就只能靠"上一屏刚读过哪个标题"猜是哪张表。
   * 值一律**复用版面已有的标题键**,禁为本 prop 新造词条(那就是第二份口径)。
   * 渲染为 `sr-only` 的 `<caption>`(caption 必须是 table 首子元素,故由本件占位)。
   */
  caption?: string
  /** URANIUM_V1 D10(令⑪):空态显隐(宿主声明式;默认 = 官方 `Empty` 习语) */
  empty?: boolean
  /** URANIUM_V1 D10(令⑪):首载骨架显隐(默认 = 官方 `Skeleton` 习语) */
  loading?: boolean
  /* **`align-end` 已物理退役（FERRUM_V1 D1 / ADR-FR-02，改判 ZIRCONIUM_V1 D7）**：
     旧 opt-in 归位带把余量放在末列 ink **左侧**，直接打断与前一列的内容墨距
     （业主反例之二「Token↔费用」的组成之一）。末列右缘锚定现由**尾带吸收**承担
     —— 富余余数 R 落末列（`colWidth.ts::distributeSurplus`），ink 保持左贴。 */
  /**
   * **稠密台账的独立横滚**(EUROPIUM_V1 D6,第六十一次业主令④「表格列表中所有内容
   * 都禁止被截断」)。
   *
   * 11 列请求台账 Σ 名义宽 > `TABLE_CONTENT_MIN_PX` ⇒ 「不横滚」与「不截断」不可兼得;
   * 业主裁定该表改吃独立横滚。表宽下限由**本件样式块**承载(业务面零任意值类 ——
   * OP-16 臂;Tailwind 无 1560px 标准档)⇒ 窄容器横滚而非压缩/裁切;
   * 卡片档由下方 `@container` 规则解除下限。opt-in 面 = `lib/columns.ts::SCROLL_TABLES`。
   */
  wideScroll?: boolean
}>()

/**
 * **键值侧向 = 单一契约（NEPTUNIUM_V1 D4，第七十四次业主令⑤）**：
 * 「键置左、值置右」，**一处实现、处处生效**。
 *
 * 历史（防再次读反）：CAESIUM V48「键左值右」→ ERBIUM 令⑤⑥「键右值左」→
 * THULIUM 令③/令⑥′ 改回「键左值右」，但留了一枚 `kvSide` prop 当逃逸位 →
 * **本批把逃逸位物理退役**：令⑤ 逐字「所有的列表在移动端视图下…必须是键置左、值置右…
 * 你可以使用一处实现处处实现的方式」，留一枚 `'right'` 开关 = 留第二份形态
 * （审计 T-07：该逃逸位与 `KvRow` 的自持方向会各自为政）。
 *
 * 侧向现由**两枚载体**承担同一语义，二者都不可翻向：
 *   * 普通格 = 本件卡片档的 `::before`（键，左贴）+ 生长臂（值轨右贴）；
 *   * `KvRow` 格（自带名的多指标格，LUMEN D10）= `components/app/KvRow.vue` 自己的两轨
 *     （`kv-label` 左 + `kv-value` 右）——**同一契约的第二（也是唯一另一）载体**，
 *     非表格语境（弹层/设置卡）同样如此，故「一处生效」在宿主之外也成立。
 */

const host = ref<HTMLElement | null>(null)
/** 列标签同步的观察器(表头 subtree + 表体 childList;见 `scopeObserves`) */
let observer: MutationObserver | null = null
/** 表本体晚挂载时的重挂钩(只盯 host 的直接子节点,不含 subtree) */
let outer: MutationObserver | null = null
let frame = 0
/** 下一帧同步是否必须重测墨宽（档位翻转可复用缓存列宽）。 */
let pendingRemeasure = true
/**
 * 上一次同步的**列签名**(OSMIUM_V1 D1 · 不变量 V64)。
 *
 * 勾选表头 Checkbox 会挂载/卸载 `CheckIcon` ⇒ 表头 subtree 观察器照样被触发;
 * 旧形态每次触发都走一遍「逐表头 `getComputedStyle` + 全表逐格 `querySelector` +
 * 至多 4 次 dataset 写」(100 行 × 9 列 ≈ 900 格/次)⇒ 每次勾选让整个表样式失效,
 * 再喂给 `TruncatedText` 的共享观察器一轮重测 = 业主所见「全选一卡一卡」。
 * 列标签 / 对齐 / 归位的唯一来源是**表头**:表头没变 ⇒ 这趟走查必然产出同样结果,
 * 故签名相同即返回。签名含格数 ⇒ 行的增删照样重发标签(V20 语义不破)。
 *
 * `ponytail:` 上限 = 表头与格数都不变、只有格内结构从裸文本换成 `KvRow` 时不补标签;
 * 要覆盖就把格结构折进签名(一次 dataset 摘要),当前实现零命中该形态。
 */
let lastSig = ''

/**
 * `wide-scroll` 表的表宽下限（px）。初值 = `columns.ts::REQUEST_LEDGER_MIN_PX`（登记档位序
 * 的 Σ，门禁 `metrics.spec` 与页面档位序对账的那一枚），运行期由 D1 的派生宽抬升到
 * `max(常量, Σ派生宽)` ⇒ **加宽任一列都会同源地抬高下限**，不再挤压邻列（审计 CW-01/CW-02）。
 */
const minPx = ref(REQUEST_LEDGER_MIN_PX)

/* ── NEPTUNIUM_V1 D1：列宽测量的两个原语（DOM 胶水；纯逻辑住 `lib/colWidth.ts`） ── */

/** 离屏 2D 上下文（只用于 `measureText`；jsdom 无 canvas ⇒ 返回 null，派生退化为「只吃声明地板」）。 */
let inkCtx: CanvasRenderingContext2D | null | undefined
/**
 * 列头墨宽缓存。键 = `font\0text` ⇒ 上界 = 字号档 × (列头文案 × 语种)，量级 10^2；
 * 仍设硬上限并在越界时整体清空（`R8`/令⑧ 的「无无界增长面」纪律，禁裸 Map 无限长）。
 */
const INK_CACHE_MAX = 512
const inkCache = new Map<string, number>()

function measureInk(text: string, font: string): number {
  const key = `${font}\u0000${text}`
  const hit = inkCache.get(key)
  if (hit !== undefined) return hit
  if (inkCtx === undefined) {
    try {
      inkCtx = document.createElement('canvas').getContext('2d')
    }
    catch {
      inkCtx = null
    }
  }
  let width = 0
  if (inkCtx) {
    inkCtx.font = font
    width = inkCtx.measureText(text).width
  }
  if (inkCache.size >= INK_CACHE_MAX) inkCache.clear()
  inkCache.set(key, width)
  return width
}

/**
 * 该列实测 CSS font 简写。**必须用算样式**而不是写死 `500 14px 'Inter Variable'`：
 * 字体族/字号/字重任一由主题或无障碍设置改动时，量错字体就是 `KNOWN_MAX_PX.label` 那类
 * 「登记值其实是回退字体」事故的成因（审计 T-04）。
 */
function fontOf(el: HTMLElement): string {
  const cs = getComputedStyle(el)
  return `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`
}

function padXOf(el: HTMLElement): number {
  const cs = getComputedStyle(el)
  return (Number.parseFloat(cs.paddingLeft) || 0) + (Number.parseFloat(cs.paddingRight) || 0)
}

/**
 * 「列头文本/字体/内边距」三元组的**按 class 去重缓存**（NEPTUNIUM_V1 D1 性能收口）。
 *
 * 病灶（实测）：`p01` 的「侧栏展开⇄图标栏 ×8」用例逐次跨越堆叠断点 ⇒ 每次都走一遍
 * `syncColumns()`，而旧形对**每一枚表头**调 `getComputedStyle`（触发样式重算）并给
 * **每一格**写 `--col-w`（100 行 × 10 列 = 1000 次 style 写）⇒ 最长长任务 104ms 超预算 90ms。
 * 收口两条：① 字体/内边距按 `className` 去重（同档同值，量级 = 档位数 ≈15，不是格数）；
 * ② `--col-w` 只写 `<th>`（`table-layout: fixed` 的列宽由**首行**（thead）决定，
 * 单元格上的宽度本就不参与布局）⇒ 写入量 1000 → 10。
 * 缓存键含 class ⇒ 主题/字号变化改变算样式时旧键自然失配（不是「永久缓存」）。
 */
const metricCache = new Map<string, { padXPx: number, font: string }>()
const METRIC_CACHE_MAX = 256

function metricsOf(el: HTMLElement): { padXPx: number, font: string } {
  const key = el.className
  const hit = metricCache.get(key)
  if (hit) return hit
  const value = { padXPx: padXOf(el), font: fontOf(el) }
  if (metricCache.size >= METRIC_CACHE_MAX) metricCache.clear()
  metricCache.set(key, value)
  return value
}

/* ── FERRUM_V1 D1：值墨宽测量（FR-02 收口；DOM 胶水，纯逻辑仍在 `lib/colWidth.ts`） ── */

/**
 * 值墨测量的**原子件**选择器（自带宽度的控件/图标）：文本节点走 Range 几何，
 * 而 Badge/Switch/Checkbox/SVG 这类「无文本或文本被包裹」的内容必须按**盒右缘**补采，
 * 否则开关列的墨宽被量成 0（列宽缩到内容下界之下）。与卡片档增长臂的豁免集
 * （`badge/switch/button/checkbox`）同族，另加 `svg/img`（图标是可见墨迹，
 * 含 Token 格的箭头 / 延迟格的竖线 / 信息图标）。
 *
 * **`tooltip-trigger` 为什么必须进列表（ZINC_V1 D5 实测）**：`AppTooltip` 的
 * `TooltipTrigger` 是 `as-child`，它把自身 `data-slot="tooltip-trigger"` **合并到子元素
 * 并覆盖**子元素原有的 `data-slot`（同 `AppNavMenu`/`SidebarMenuButton` 在册的同一现象）。
 * 于是「徽标套 Tooltip」后 `[data-slot="badge"]` 命中 0 ⇒ 徽标的盒宽不再进墨宽
 * ⇒ 列宽按**文本墨**算（少算徽标自身 `px-2` + 边框 = 9px）⇒ 徽标溢出格内容盒
 * （e2e `m01 [iii]` 实测 `/models` `/producer` ×1024/1280：`"不可用"` 越界 +6px）。
 * 补采触发器盒右缘即修；**判据零放宽**（溢出判据原样）。
 */
/**
 * WO-154 令④:控件列的值墨必须量**控件盒**而非盒内散件。`select-trigger` 缺采
 * 曾令凭证可见性列只量到 Chevron 16px ⇒ 列宽塌到表头墨宽、触发器文字区≈4px
 * 被 truncate 吞掉(真浏览器实证;jsdom 无布局,恒走 declared 分支故单测看不见)。
 * 采集面加 `select-trigger` 后量到触发器整盒,列宽 = 声明档,w-full 随列稳定。
 */
const ATOMIC_INK_SELECTOR = '[data-slot="badge"],[data-slot="switch"],[data-slot="button"],[data-slot="checkbox"],[data-slot="tooltip-trigger"],[data-slot="select-trigger"],svg,img'

/**
 * 单格「值墨宽」（px）= 内容右缘相对**格内容盒左缘**的最大延伸。
 *
 *  * 文本节点：`Range` 几何 —— nowrap 文本的**布局宽度与容器宽无关**（裁切是绘制期
 *    行为），因此被 `overflow:hidden` 裁掉的长值照样量到全宽（否则会与列宽形成
 *    「越裁越窄」的自锁）；`sr-only` 等值文本轨（1px 裁切盒）不属可见墨迹，拒之。
 *  * 原子件：`getBoundingClientRect().right`（贴片右缘就是可见墨迹右缘）。
 *  * `padL` 由同列表头的实测内边距折半给出（表头 `px-2` 与单元格 `p-2` 同源；
 *    逐格读算样式会把「按 class 去重」的收口（p01 教训）原样打掉）。
 */
function cellInkWidth(cell: HTMLElement, padL: number): number {
  const cellBox = cell.getBoundingClientRect()
  const baseLeft = cellBox.left + padL
  // 本格**内容盒宽**（px）：`clientWidth` = 内容 + 内边距（无边框），减两侧内边距即内容宽。
  const contentWidth = cell.clientWidth - padL * 2
  let right = baseLeft
  const walker = document.createTreeWalker(cell, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) => {
      const parent = node.parentElement
      return parent && parent.closest('.sr-only') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT
    },
  })
  const range = document.createRange()
  // jsdom 的 `Range` 无 `getBoundingClientRect`（测试环境）⇒ 量不出时整体返回 0，
  // 派生退化为「表头 + 内容下界」（与无 canvas 的 measureInk 同一套退化纪律）。
  if (typeof range.getBoundingClientRect !== 'function') return 0
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    range.selectNodeContents(node)
    const rect = range.getBoundingClientRect()
    if (rect.width > 0 && rect.right > right) right = rect.right
  }
  for (const el of cell.querySelectorAll(ATOMIC_INK_SELECTOR)) {
    const rect = el.getBoundingClientRect()
    if (rect.width <= 0) continue
    // **拉伸件不进墨宽**（盒宽 == 本格内容宽 ⇒ 它只是「铺满」，自带尺寸为 0）：
    // 典型 = `TruncatedText` 的 `block truncate` 触发器（ZINC_V1 D5 起
    // `tooltip-trigger` 也在采集面内，若不排除它，每次同步都会「列宽 → 盒宽 → 墨宽
    // → 列宽」正反馈 +2×padding，直到截断上界 ⇒ 中间列吃富余的 v3 病灶原地复活，
    // e2e `j19`/`m01` 的墨距上界当场红）。自带尺寸的原子件（徽标 / 开关 / 图标 /
    // 包裹徽标的触发器）盒宽 ≠ 内容宽，照采。
    if (Math.abs(rect.width - contentWidth) <= 0.5) continue
    if (rect.right > right) right = rect.right
  }
  return right - baseLeft
}

/**
 * 按列聚合值墨宽（RK-02：按列聚合 + 上界绑定即早退，避免 100 行 × 10 列的全量表走查
 * 拖爆帧预算；本函数只在**签名变化**的那一趟跑，resize 重修走 `reapplyDistribution`）。
 *
 *  * 无名控件列（勾选/操作）跳过：其列宽 = 声明宽（控件几何），值墨不进公式；
 *  * `colspan` 格（展开行/空态行）跳过：跨列格不属于任何单列；
 *  * 截断上界已绑定的列跳过后续行：已测墨宽 + 内边距 + ε ≥ 上界 ⇒ 值侧已被上界压住，
 *    再测也不会改变派生（长值由截断载体负责，禁无声裁切）。
 */
/**
 * AMERICIUM D11(令⑩):首帧墨宽测量的**单趟格数上限**。
 *
 * 100 行 × 10 列 = 1000 次 `getBoundingClientRect` 在一个同步任务里,1C1G 上是
 * 可感长任务。列宽只需「足够代表本列最大值」的样本:取前 240 格(约 30 行 × 8 列)
 * 同步测,剩余行由 `TruncatedText` 的逐格截断提示兜底;表宽/对齐判据不变。
 */
const MEASURE_CELL_LIMIT = 240

function measureValueInk(
  cells: NodeListOf<HTMLTableCellElement>,
  labels: readonly string[],
  padXPx: readonly number[],
  capPx: readonly number[],
): number[] {
  const ink = new Array<number>(labels.length).fill(0)
  for (const cell of [...cells].slice(0, MEASURE_CELL_LIMIT)) {
    const i = cell.cellIndex
    if (i < 0 || i >= labels.length) continue
    // v4：末列空表头 = 操作列，必须实测控件簇宽度（AC-03）；其余无表头列（勾选）
    // 仍跳过 —— 勾选列宽由声明几何固定，值墨不进公式。
    const isAction = i === labels.length - 1 && !labels[i]
    if (!labels[i] && !isAction) continue
    if (cell.colSpan > 1) continue
    if (!cell.firstChild) continue
    const cap = capPx[i] ?? 0
    if (cap > 0 && ink[i]! + (padXPx[i] ?? 0) + COL_WIDTH_EPSILON_PX >= cap) continue
    const width = cellInkWidth(cell, (padXPx[i] ?? 0) / 2)
    if (width > ink[i]!) ink[i] = width
  }
  return ink
}

/**
 * 控件列（check/state/action）的**控件簇墨宽**（px）。
 *
 * 为什么不能用 `cellInkWidth`：那一量法取「内容左缘 → 最右墨缘」，对右贴的控件列
 * 恒等于整格内容宽（自反馈到声明宽）。控件簇是**右贴的独立几何** ⇒ 取原子件
 * `right.max − left.min`；开关 32 ⇒ 状态列 48；单枚 More 32 ⇒ 操作列 48；
 * Uptime 30 根 3px/2px gap ⇒ 148 ⇒ 状态列 164（Q-10 A）。零值 = 量不出（jsdom），
 * 由 `baseColumnWidthPx` 回落声明宽。
 */
function measureControlInk(
  cells: NodeListOf<HTMLTableCellElement>,
  count: number,
  kinds: readonly (ColumnMeasureInput['kind'] | undefined)[],
): number[] {
  const ink = new Array<number>(count).fill(0)
  for (const cell of [...cells].slice(0, MEASURE_CELL_LIMIT)) {
    const i = cell.cellIndex
    if (i < 0 || i >= count || cell.colSpan > 1) continue
    if (kinds[i] !== 'check' && kinds[i] !== 'state' && kinds[i] !== 'action') continue
    let left = Number.POSITIVE_INFINITY
    let right = Number.NEGATIVE_INFINITY
    for (const el of cell.querySelectorAll<HTMLElement>(ATOMIC_INK_SELECTOR)) {
      const rect = el.getBoundingClientRect()
      if (rect.width <= 0) continue
      left = Math.min(left, rect.left)
      right = Math.max(right, rect.right)
    }
    if (right > left) ink[i] = Math.max(ink[i]!, right - left)
  }
  return ink
}

/** 本趟的测量输入（容器 resize 时只重算富余分配，不重测墨宽 —— 见 `reapplyDistribution`）。 */
let lastInputs: ColumnMeasureInput[] | null = null
let lastHeads: HTMLElement[] = []
/** 单元格元数据签名：只改容器宽/富余时不重写 1000 格属性。 */
let lastMetaSig = ''
/** 最近一次分配用的容器宽与追齐剩余帧（FERRUM_V1 D1；见 `chaseContainer`）。 */
let lastContainerPx = -1
let chasing = 0

/** 表格宿主内容宽（表体的 `w-full` 宿主 = `table-container`；缺失时回落宿主自身）。 */
function containerWidthOf(root: HTMLElement): number {
  return root.querySelector<HTMLElement>('[data-slot="table-container"]')?.clientWidth ?? root.clientWidth
}

function planWithContainer(containerPx: number): ColumnWidthPlan[] {
  if (!lastInputs) return []
  // FERRUM_V1 D1 修正（e2e 聚焦跑实测）：`wide-scroll` 表的渲染宽 = `max(容器宽,
  // 表宽下限)` —— CSS `min-width` 胜出 `w-full`。若计划仍按**容器宽**分配富余，
  // `table-fixed` 会把「下限 − Σ列宽」的差额**按比例**摊给所有列 ⇒ 中间列的墨距
  // 当场失守（1440/1280 实测 90–128px）。
  // 故计划目标 = `max(容器宽, 表宽下限)`：差额全数落**末列尾带**（v3.1 零分配），
  // Σ`widthPx` ≡ 渲染宽 ⇒ 浏览器零按比例摊派（`applyColumnWidths` 的分配律承诺）。
  const base = planColumnWidths(lastInputs, measureInk, 0)
  const target = props.wideScroll
    ? Math.max(containerPx, REQUEST_LEDGER_MIN_PX, planBaseTotalPx(base))
    : containerPx
  return planColumnWidths(lastInputs, measureInk, target)
}

/**
 * 列标签 / 对齐 / 操作列三枚数据属性由**同一趟**表头读取写入(同源 ⇒ 表头改词或
 * 改对齐,卡片档自动随动)。含 `KvRow` 的格自持其名 ⇒ 不吃列标签(LUMEN D10)。
 */
function syncColumns(remeasure = true): void {
  const root = host.value
  if (!root) return
  const heads = [...root.querySelectorAll<HTMLElement>('[data-slot="table-head"]')]
  if (heads.length === 0) return
  // AC-04:列头作用域由本件同源写入(注册表副本 `TableHead` 与上游逐字节,不改基元)。
  // 全站表头一律 thead 内的列头(实测零行头 th)⇒ 常量 `col`,不按位置推断。
  for (const head of heads) {
    if (!head.hasAttribute('scope')) head.setAttribute('scope', 'col')
  }
  const labels = heads.map(head => (head.textContent ?? '').trim())
  const aligns = heads.map((head) => {
    const v = getComputedStyle(head).textAlign
    return v === 'start' || v === 'left' ? 'start' : v
  })
  // 勾选列 = 表头里坐着 Checkbox 本身(无文字)⇒ 与「空表头 = 操作列」判据同形;
  // 不分开则两列同时被绝对定位到行首右上 ⇒ 16/32px 相交(m01 [iv] 实测 UsersPage)。
  const checks = heads.map(head => !!head.querySelector('[role="checkbox"],input[type="checkbox"]'))
  // **ASTATINE_V1 D7（第八十四次业主令⑦）**：呈现类型 = 调用点显式声明
  // `data-col-display`（八型闭集），未声明时按几何回落：
  //   * check / state ⇒ control（首行控件带，无标签）
  //   * 末列空表头 ⇒ action（行操作，无标签）
  //   * 其余 ⇒ metric（标签 + 值，两列网格）
  // 旧「首数据列 = 身份头」启发式物理退役：请求台账的时间列、用量表的日期列
  // 都不再被误当实体名。身份头只认显式 `data-col-display="identity"`。
  const DISPLAYS = new Set([
    'identity', 'metric', 'metric-wide', 'multi', 'mono', 'icon', 'control', 'action',
  ])
  const kinds: ColumnMeasureInput['kind'][] = heads.map((head, i) => {
    const explicit = head.dataset.colKind
    if (explicit === 'check' || explicit === 'state' || explicit === 'action') return explicit
    if (checks[i]) return 'check'
    if (!labels[i] && i === heads.length - 1) return 'action'
    if (labels[i] && declaredWidthPx(head.className) > 0 && declaredWidthPx(head.className) <= 64) return 'state'
    return 'data'
  })
  const displays = heads.map((head, i) => {
    const explicit = head.dataset.colDisplay
    if (explicit && DISPLAYS.has(explicit)) return explicit
    if (kinds[i] === 'check' || kinds[i] === 'state') return 'control'
    if (kinds[i] === 'action') return 'action'
    return 'metric'
  })
  const identityIndex = displays.indexOf('identity')
  // DOM 自证位：列角色写回表头，供 e2e 几何（m01/t04）与调试读取。
  // data-col-kind 只服务宽度测量；呈现布局只读 data-col-display。
  heads.forEach((head, i) => {
    head.dataset.colKind = kinds[i]
    head.dataset.colDisplay = displays[i]
  })
  hasSecondary.value = heads.some(head => head.dataset.colPriority === 'secondary')
  // 列宽派生（与标签/对齐同源同趟）。输入 = 本表真实列头文本 + 实测内边距/字体 +
  // 实测值墨宽 + 声明（截断上界）+ 列角色 ⇒ 组件不关心那一列是什么指标（令①）。
  const inputs: ColumnMeasureInput[] = heads.map((head, i) => {
    const metrics = metricsOf(head)
    return {
      headerText: labels[i] ?? '',
      className: head.className,
      padXPx: metrics.padXPx,
      font: metrics.font,
      kind: kinds[i],
    }
  })
  const cells = root.querySelectorAll<HTMLTableCellElement>('[data-slot=table-cell]')
  // 档位翻转（侧栏折叠）只改变容器宽，列头文本/角色未变 ⇒ 复用上次墨宽；
  // 全表 1000 格 Range 测量是 134ms 长任务的来源，不能每帧重跑。
  const reuseInk = !remeasure && lastInputs !== null && lastInputs.length === inputs.length
    && lastInputs.every((prev, i) => prev.headerText === inputs[i]!.headerText
      && prev.className === inputs[i]!.className
      && prev.kind === inputs[i]!.kind)
  let measured: ColumnMeasureInput[]
  if (reuseInk) {
    measured = inputs.map((x, i) => ({ ...x, valueInkPx: lastInputs![i]!.valueInkPx ?? 0 }))
  }
  else {
    // 控件列不吃声明上界：操作列宽必须由**实测控件簇**给出（AC-03）。
    const caps = inputs.map((x, i) => (kinds[i] === 'action' || kinds[i] === 'state' ? 0 : declaredWidthPx(x.className)))
    const valueInk = measureValueInk(cells, labels, inputs.map(x => x.padXPx), caps)
    const controlInk = measureControlInk(cells, heads.length, kinds)
    measured = inputs.map((x, i) => ({
      ...x,
      valueInkPx: controlInk[i] || valueInk[i] || 0,
    }))
  }
  lastInputs = measured
  lastHeads = heads
  const containerPx = containerWidthOf(root)
  lastContainerPx = containerPx
  const plan = planWithContainer(containerPx)
  // CHROMIUM_C-1:归位带(th/td 同批写属性,否则表头与单元格对齐分叉,`m01 [vii]` 判据破)。
  // **必须排在 checks 之后**:勾选列表头同样「无文字」,不排它就会给勾选列挂上归位带
  // ⇒ 表头右贴而单元格左贴(e2e `m01 [vii]` 首跑即红:`col[0] th=right td=left`)。
  heads.forEach((head, i) => {
    if (checks[i]) {
      head.removeAttribute('data-col-action')
      return
    }
    // **PLUMBUM_V1 D9(令⑬ / 审计 PB-50 风险③)**:空表头 ⇒ 操作列的旧判据会把
    // **任意**空表头列(图标列头/组件列头/sr-only 列头)在卡片档搬到行首右上
    // (`order:-1` + `margin-inline-start:auto`)= 静默错位。现限定为**末列**
    // (操作列在版面约定上恒尾;勾选列另由 `checks` 分支处理)。
    const isAction = !labels[i] && Boolean(aligns[i]) && i === heads.length - 1
    if (isAction) head.setAttribute('data-col-action', '')
    else head.removeAttribute('data-col-action')
  })
  // OSMIUM D1(V64): 表头三事实(标签/对齐/勾选列)与格数未变 => 跳过全表逐格走查。
  // 勾选表头 Checkbox 的图标增删同样会触发观察器,旧形态每次都重排 900 格并让样式整体失效。
  //
  // TOPAZ_V1 D18(令⑯):签名**必须纳入行身份**。旧形态只含 `cells.length` ⇒
  // 等行数换页(1→2→3 全满页,格数不变)命中 early-return ⇒ 新挂载的 `<td>` 未获
  // `data-col-*`,而 `<thead>` 静态未卸载(属性仍在)⇒ 表头与单元格分叉
  // (宽档末列/操作列对齐错、窄档标签丢失)。行身份指纹 = 表体文本的长度 + 首尾片段
  // (换页必换内容;O(rows) 读取一次,远廉于 900 格写)。
  //
  // FERRUM_V1 D1：**基宽**进签名（不是渲染宽）—— 富余分配随容器变（resize 重修走
  // `reapplyDistribution`），把它放进签名会让同档 resize 每次都重跑全量测量；
  // 基宽变化 = 墨宽/上界/文本真变了（字体装载后的 T-04 型失配照样被清签名兜住）。
  const body = root.querySelector<HTMLElement>('[data-slot="table-body"]')
  const bodyText = body?.textContent ?? ''
  const sig = JSON.stringify([
    heads.length,
    cells.length,
    labels,
    aligns,
    checks,
    kinds,
    displays,
    identityIndex,
    heads.map(head => head.dataset.colPriority ?? ''),
    bodyText.length,
    bodyText.slice(0, 48),
    bodyText.slice(-48),
    plan.map(column => column.basePx),
  ])
  if (sig === lastSig) return
  lastSig = sig
  // 单元格元数据（标签/对齐/角色/操作列）与容器宽无关：同签名只重算列宽，不重写 900 格。
  const metaSig = JSON.stringify([
    heads.length,
    labels,
    aligns,
    checks,
    kinds,
    displays,
    identityIndex,
    heads.map(head => head.dataset.colPriority ?? ''),
    bodyText.length,
    bodyText.slice(0, 48),
    bodyText.slice(-48),
  ])
  const rewriteCells = metaSig !== lastMetaSig
  lastMetaSig = metaSig
  applyColumnWidths(heads, plan)
  if (rewriteCells) for (const el of cells) {
    const cell = el as HTMLTableCellElement
    // 列序 = 原生 `cellIndex`(零分配);旧形态 `[...parent.children].indexOf(cell)`
    // 每格分配一个数组 ⇒ 100 行 × 8 列 = 800 次分配/次同步(R8 卡顿源之一)
    const index = cell.cellIndex
    if (cell.querySelector('[data-slot="kv-row"]')) {
      delete cell.dataset.colLabel
      delete cell.dataset.colAlign
      delete cell.dataset.colCheck
      delete cell.dataset.colAction
      continue
    }
    const label = labels[index]
    const align = aligns[index]
    // IODINE_V1 D8 → ASTATINE_V1 D7：卡片档样式钩子 = 八型呈现角色 + 显式身份头。
    cell.dataset.colKind = kinds[index] ?? 'data'
    cell.dataset.colDisplay = displays[index] ?? 'metric'
    const priority = heads[index]?.dataset.colPriority
    if (priority === 'secondary') cell.dataset.colPriority = 'secondary'
    else delete cell.dataset.colPriority
    if (index === identityIndex) cell.dataset.colIdentity = ''
    else delete cell.dataset.colIdentity
    if (checks[index]) {
      delete cell.dataset.colLabel
      delete cell.dataset.colAlign
      delete cell.dataset.colAction
      cell.dataset.colCheck = ''
      continue
    }
    // 要求⑨:空表头且非左贴的列 = 操作/状态类列 ⇒ 卡片档归位行首右上
    const isAction = !label && Boolean(align) && index === heads.length - 1
    if (label) cell.dataset.colLabel = label
    else delete cell.dataset.colLabel
    if (align && align !== 'start') cell.dataset.colAlign = align
    else delete cell.dataset.colAlign
    if (isAction) cell.dataset.colAction = ''
    else delete cell.dataset.colAction
  }
}

/**
 * 把派生宽落到 DOM（FERRUM_V1 D1 标准 v3）—— **全站唯一的列宽写入点**。
 *
 *  * 只写 `<th>`：`table-layout: fixed` 下列宽由**首行**（thead）决定，单元格宽度不参与
 *    布局；给每一格写一遍 = 100 行 × 10 列 = 1000 次 style 写（p01 帧预算实测超限）。
 *  * Σ`widthPx` 恒 = `max(Σ基宽, 容器宽)`（`planColumnWidths` 的分配律）⇒ `table-fixed`
 *    没有任何富余可被浏览器**按比例摊派**（CHROMA D2 病灶的根；`data-col-absorb` 链已退役）。
 *  * `wide-scroll` 表的表宽下限由 **Σ基宽** 抬升（不写 px 魔数）：
 *    `max(REQUEST_LEDGER_MIN_PX, Σbase)`，常量仍是首帧/bootstrap 与门禁的对账面。
 *  * **双写 `--col-w`(px) + `--col-pct`(百分比)**（FERRUM_V1 D1 修正,m01 动画臂实测）：
 *    渲染宽吃百分比,px 仍是「宽度事实」的载体（单测/门禁/探针读它,零漂移:两值同点派生）。
 *    为什么渲染不吃 px：容器宽过渡（侧栏折叠 300ms 逐帧 24px）时,px 计划**天然落后过渡
 *    一步**（RO 回调在布局后、本轮绘制前）⇒ 每帧 `sw-cw = 24px`（实测 /console/users @1024
 *    逐帧 24px 横滚）。百分比由浏览器在**同一次布局**里按当前容器折算 ⇒ 任意帧
 *    Σ列宽 ≡ 表宽（表=100% 容器）⇒ 零溢出；稳态时容器 = 计划目标和 ⇒ 百分比 ⇒ 恰等于
 *    计划 px（分配律不变,尾带照落末列）。
 */
function applyColumnWidths(
  heads: HTMLElement[],
  plan: readonly ColumnWidthPlan[],
): void {
  // Σ 恒 > 0（无名控件列也有声明宽）;`|| 1` 只防计划为空时的除零。
  const total = plan.reduce((sum, column) => sum + column.widthPx, 0) || 1
  heads.forEach((head, i) => {
    const column = plan[i]
    if (!column) return
    head.style.setProperty('--col-w', `${column.widthPx}px`)
    head.style.setProperty('--col-pct', `${((column.widthPx / total) * 100).toFixed(6)}%`)
  })

  if (props.wideScroll) {
    minPx.value = Math.max(REQUEST_LEDGER_MIN_PX, planBaseTotalPx(plan))
  }
}

/**
 * 容器宽变化（同档位内 resize / 侧栏折叠动画）时的**廉价重修**（FERRUM_V1 D1）：
 * 只重算富余分配与 `--col-w` 写入（每表 ≤N 次 style 写），不重跑墨宽测量
 * —— 全量测量只在签名变化的那一趟跑（OSMIUM V64 / p01 帧预算纪律）。
 * 没有这一条，Σ列宽 ≠ 容器宽 会让 `table-fixed` 把差额按比例摊给所有列（旧病灶）。
 */
function reapplyDistribution(): void {
  if (!lastInputs || !host.value) return
  const w = containerWidthOf(host.value)
  lastContainerPx = w
  applyColumnWidths(lastHeads, planWithContainer(w))
}

/**
 * 宽度过渡期间的**逐帧追齐**(FERRUM_V1 D1 修正;m01 动画臂 @1024 实测 24px/帧)。
 *
 * 背景:渲染宽已由 `--col-pct`（百分比,与容器同帧折算）承担 ⇒ 过渡态本身零溢出。
 * 本循环保的是**px 事实的新鲜度**:`--col-w` 是单测/门禁/探针读的「计划宽」,
 * 过渡中它每帧落后一步（RO 回调在布局后、本轮绘制前）⇒ rAF 追齐把它推到与容器同步
 * 的最终值。稳态（宽度不再变）⇒ 倒计时归零即停摆,零写入,零空转。
 */
function chaseContainer(): void {
  if (!host.value || !lastInputs) { chasing = 0; return }
  const w = containerWidthOf(host.value)
  if (w !== lastContainerPx) {
    reapplyDistribution()
    chasing = CHASE_FRAMES
  }
  else {
    chasing -= 1
  }
  if (chasing > 0) requestAnimationFrame(chaseContainer)
  else chasing = 0
}

/** 过渡追齐的帧预算（侧栏折叠 ≈ 200ms ≈ 12 帧；变化中自动续期，稳态即停）。 */
const CHASE_FRAMES = 12

function beginChase(): void {
  if (chasing > 0) return
  chasing = CHASE_FRAMES
  requestAnimationFrame(chaseContainer)
}

function scheduleSync(remeasure = true): void {
  if (remeasure) pendingRemeasure = true
  if (frame) return
  frame = requestAnimationFrame(() => {
    frame = 0
    const full = pendingRemeasure
    pendingRemeasure = false
    syncColumns(full)
  })
}

/**
 * 观察面按「谁会改列标签」收窄(RHODIUM D8,业主要求⑧全选卡顿根因 ①):
 * 旧形态对整表 `{childList, subtree, characterData}` ⇒ **勾选本身**挂载/卸载
 * `CheckIcon` 也算一次变更 ⇒ 每次勾选全表 700–900 格走查(全选 = 100 次合并)。
 * 现:表头 = 文字/结构可变(标签与对齐的唯一来源);表体 = 只关心**行的增删**
 * (新行要补标签),格内内容变动一律不再惊动同步。
 * 外层 childList(不含 subtree)= 表在骨架之后才挂载时的重挂钩,一次性的廉价保险。
 */
function scopeObserves(): boolean {
  if (!host.value || observer) return Boolean(observer)
  const head = host.value.querySelector('[data-slot="table-header"]')
  const body = host.value.querySelector('[data-slot="table-body"]')
  if (!head || !body) return false
  observer = new MutationObserver(() => scheduleSync())
  observer.observe(head, { childList: true, subtree: true, characterData: true })
  observer.observe(body, { childList: true })
  return true
}

/**
 * **跨 46rem 档位切换的再同步**(LUTETIUM_V2 D7,审计 LU-41)。
 *
 * 病灶:列标签 / 对齐 / 归位全在**挂载那一刻**从表头算样式读出(`syncColumns`),
 * 之后只有「表头 DOM 变动 / 表体行增删」会再触发。而档位切换是**纯 CSS** 事件
 * (容器宽跨 `46rem`,`@container` 规则生效面翻转)—— 表头算样式里的文本方向
 * 因此可能变,`td[data-col-align]` 却停在旧值 ⇒ 卡片档与表头分叉(LU-41 的
 * 「跨档滞留」)。
 *
 * 实现取舍:
 *  - 只在**档位侧翻转**时重跑(`< 46rem` ⇄ `>= 46rem`),不是每帧 resize ——
 *    `syncColumns` 要读全表文本做行身份指纹,按帧调用等于把折叠动画变成重排风暴;
 *  - 档位侧用**与 CSS 同一把尺**判定:容器查询里的 `rem` 以根字号解析,故
 *    阈值 = `46 × 根字号`(不是硬编码 736px;根字号可被无障碍设置放大);
 *  - `lastSig` 清空 ⇒ 即便算样式读数恰好相同,也保证这趟真的走完(而不是被
 *    签名早退吞掉);`ResizeObserver` 观察宿主自身(宿主 = 容器查询的容器);
 *  - 数据结构变化的老路径不动(本观察器只负责档位,不替代 MutationObserver)。
 */
let widthObserver: ResizeObserver | null = null
let narrowSide: boolean | null = null

function containerNarrow(): boolean {
  const el = host.value
  if (!el) return false
  const rootFont = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16
  // 46rem = 下方样式块里**卡片档容器查询**的断点(与 `columns.ts::TABLE_STACK_MAX_PX`
  // 的等值由 `metrics.spec` 绑定测试守);此处按同一把尺判定,故本注释**不重抄**
  // 那条 at-rule 字面量 —— 样式块锚点必须唯一(`stack-and-focus` 的块提取按首命中)。
  return el.clientWidth < 46 * rootFont
}

function onHostResize(): void {
  if (!host.value) return
  const narrow = containerNarrow()
  if (narrow !== narrowSide) {
    narrowSide = narrow
    lastSig = ''
    scheduleSync(false)
    beginChase()
    return
  }
  // 同档位内的宽度变化（侧栏折叠 / 分窗）：重算富余分配（Σ列宽 ⇄ 容器宽恒等，
  // 不给 `table-fixed` 留下按比例摊派的余量），不重跑墨宽测量。
  // SEABORGIUM_V1 D1(令①):仅当容器宽**实际改变 ≥1px** 才重分配 —— 连续窗口缩放时
  // ResizeObserver 反复投递,同一宽度重复 reapply + chase 是纯冗余(亚像素抖动/稳态
  // 零写入);真实变宽仍逐帧追齐,自然收缩/放大体验不回退(与 chaseContainer 的
  // `w !== lastContainerPx` 同源,同一把尺)。
  const w = containerWidthOf(host.value)
  if (lastContainerPx != null && Math.abs(w - lastContainerPx) < 1) return
  reapplyDistribution()
  // 过渡态（宽度还在逐帧变）⇒ 排一帧追齐；稳态一次调用即无事发生。
  beginChase()
}

watch(showSecondary, () => {
  lastSig = ''
  scheduleSync()
})

onMounted(() => {
  lastMetaSig = ''
  syncColumns()
  // NEPTUNIUM_V1 D1：`@fontsource-variable/inter` 是**惰性装载**的 webfont（逐 unicode-range），
  // 首帧量到的可能是回退字体（正是 `KNOWN_MAX_PX.label` 失真的成因，审计 T-04）⇒
  // 字体就绪后**重算一趟**（清签名，保证不被 early-return 吞掉）。`document.fonts` 缺失
  // （jsdom/旧运行时）时静默跳过：派生退化为「只吃声明地板」，不抛错。
  void document.fonts?.ready?.then(() => {
    lastSig = ''
    scheduleSync()
  })
  narrowSide = containerNarrow()
  if (!host.value) return
  outer = new MutationObserver(() => {
    scopeObserves()
    scheduleSync()
  })
  outer.observe(host.value, { childList: true })
  scopeObserves()
  widthObserver = new ResizeObserver(onHostResize)
  widthObserver.observe(host.value)
})

onBeforeUnmount(() => {
  observer?.disconnect()
  observer = null
  outer?.disconnect()
  outer = null
  widthObserver?.disconnect()
  widthObserver = null
  if (frame) cancelAnimationFrame(frame)
  frame = 0
  // 追齐循环随件卸载即刻停摆（宿主置空后下一帧自停，此处把预算清零免空转）。
  chasing = 0
})
</script>

<template>
  <div
    ref="host"
    data-stack-table
    data-hscroll
    :data-wide-scroll="props.wideScroll ? '' : undefined"
    :data-show-secondary="showSecondary ? '' : undefined"
    :style="props.wideScroll ? { '--stack-table-min-px': `${minPx}px` } : undefined"
    class="min-w-0"
  >
    <!-- ASTATINE_V1 D7（AC-37）：卡片档只收 secondary，主屏恒留金额/状态/操作。 -->
    <Button
      v-if="hasSecondary"
      variant="ghost"
      size="sm"
      class="stack-more"
      data-testid="stack-more"
      :aria-expanded="showSecondary"
      @click="showSecondary = !showSecondary"
    >
      {{ showSecondary ? t('common.hide') : t('common.more') }}
    </Button>
    <!-- 固定布局由官方 `class` 入参声明(旧 `fixed` prop 已随基元回归删除) -->
    <Table :class="cn('table-fixed', props.class)">
      <TableCaption
        v-if="props.caption"
        class="sr-only"
      >
        {{ props.caption }}
      </TableCaption>
      <slot />
    </Table>
    <!-- URANIUM_V1 D10(令⑪):统一空态/骨架槽(宿主声明式;默认渲染官方习语——
         旧形态空态/骨架全靠调用方自觉 = 漂移根因) -->
    <template v-if="props.loading">
      <slot name="loading">
        <div
          class="flex flex-col gap-2 py-4"
          data-slot="stack-table-loading"
        >
          <Skeleton
            v-for="i in 4"
            :key="i"
            class="h-10"
          />
        </div>
      </slot>
    </template>
    <template v-else-if="props.empty">
      <slot name="empty">
        <Empty
          class="py-10"
          data-slot="stack-table-empty"
        >
          <EmptyHeader>
            <EmptyTitle>{{ t('common.noResults') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
      </slot>
    </template>
  </div>
</template>

<style scoped>
/* 本件容器 = 堆叠查询容器(官方 table-container 的宽度由它决定) */
[data-stack-table] {
  container-name: stack-table;
  container-type: inline-size;
}

/* 卡片档:表头隐藏、行转卡片、每格「标签 + 值」一行。
   ⚠ 未分层组件样式优先级高于 Tailwind utilities(无需 !important),
   故格上的 `text-right` / `p-2` 等工具类在此档被有意覆盖。 */
/* 断点必须写**字面量**:`@container` 条件里吃 CSS 变量在 Chromium 恒不命中
   (实测同一容器下 `(width < 46rem)` 生效、写成变量不生效)
   ⇒ 旧形态把断点交给变量 = 卡片档从不触发 = m01 全站越界的根因。
   与 `columns.ts::TABLE_STACK_MAX_PX` 的等值由 `metrics.spec` 绑定测试守。 */
@container stack-table (width < 46rem) {
  [data-stack-table] :deep([data-slot='table']),
  [data-stack-table] :deep([data-slot='table-body']) {
    display: block;
  }

  [data-stack-table] :deep([data-slot='table-header']) {
    display: none;
  }

  /* 卡片档必须解除表格档的台账宽度下限（否则整片卡片横向滚动）。 */
  [data-stack-table] :deep([data-slot='table']) {
    min-width: 0;
  }

  /* ── IODINE_V1 D8（第八十三次业主令⑧）：卡片 = 身份头 + 指标网格 ──
     首行 = 勾选 + 身份头 + 状态/开关 + 操作；指标格两列、标签在上值在下；
     含 mono 载体（URL/Key/IP/模式）的长文本独占整行。
     行内用**全宽零高 flex 项**强制换行（order 3），杜绝指标格挤进首行；
     控件全部在流内，宽度由自身决定 ⇒ 任意长按钮/开关/Uptime 都不会与身份头重叠。 */
  [data-stack-table] :deep([data-slot='table-row']) {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 0.75rem 1rem;
    margin-bottom: 0.75rem;
    padding: 0.875rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--card);
  }

  /* 强制在首行控件带之后换行：零高、全宽、order 与指标格同组但先于它们。 */
  [data-stack-table] :deep([data-slot='table-row'])::before {
    content: '';
    flex: 1 1 100%;
    order: 3;
    height: 0;
  }

  [data-stack-table] :deep([data-slot='table-cell']) {
    display: flex;
    flex: 1 1 calc(50% - 0.5rem);
    flex-direction: column;
    align-items: flex-start;
    justify-content: flex-start;
    gap: 0.125rem;
    width: auto;
    min-width: 0;
    max-width: none;
    padding: 0;
    text-align: start;
    /* NOBELIUM D6:默认单行 —— 裸文本节点也受约束(旧 `normal` 让时间戳在
       133px 指标格内折行);`multi`/`note` 在下文显式改回换行。 */
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* 标签在上：字号/字距/色统一由卡片档给出；值在下且左贴。 */
  [data-stack-table] :deep([data-slot='table-cell'])::before {
    content: attr(data-col-label);
    order: -1;
    width: 100%;
    color: var(--muted-foreground);
    font-size: 0.6875rem;
    font-weight: 500;
    letter-spacing: 0.04em;
    line-height: 1.2;
    text-align: start;
    text-transform: uppercase;
  }

  /* 指标格落两列，排在首行控件带之后。 */
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='metric']) {
    order: 3;
  }

  /* 身份头：首数据列占首行剩余宽度，右侧控件自然贴齐；值可换行不越界。 */
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='identity']) {
    flex: 1 1 0;
    order: 1;
    min-width: 0;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='identity'])::before {
    display: none;
  }

  /* 整行型：长枚举/路径、多参数、mono 串、说明 —— 独占一行，值策略各自定义。 */
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='metric-wide']),
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='multi']),
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='mono']),
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='note']) {
    flex: 1 1 100%;
    order: 3;
  }

  /* 图标格：与身份/控件同排，不拉伸。 */
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='icon']) {
    flex: 0 0 auto;
    order: 2;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='icon'])::before {
    display: none;
  }

  /* 控件列：勾选最左、开关随后、行操作最右。 */
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='control']) {
    flex: 0 0 auto;
    order: 2;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='action']) {
    flex: 0 0 auto;
    order: 2;
    margin-inline-start: auto;
    justify-content: flex-end;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='control'])::before,
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='action'])::before {
    display: none;
  }

  /* 首行控件带：勾选最左。 */
  [data-stack-table] :deep([data-slot='table-cell'][data-col-check]) {
    flex: 0 0 auto;
    order: 0;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-check])::before {
    display: none;
  }


  /* 指标网格内的值/容器一律左贴（旧「值右贴」在卡片档整体退役）。 */
  [data-stack-table] :deep([data-slot='table-cell']) > .flex,
  [data-stack-table] :deep([data-slot='table-cell']) .flex-col {
    align-items: flex-start;
    justify-content: flex-start;
  }

  /* 八型文本策略(ASTATINE_V1 D7;NOBELIUM D6 修订):
       * identity = 单行省略 + Tooltip(旧「完整换行」= 身份头折行,撤);
       * multi / note = 完整换行,不省略;
       * metric / metric-wide / mono = 单行省略(调用点配 TruncatedText 给全值);
       * icon / control / action = 不参与文本轨(控件自身定宽)。
     禁 mono 类名启发式与首列猜测。 */
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='identity']) > :not([data-slot='kv-row']) {
    max-width: 100%;
    text-align: start;
    white-space: nowrap;
    overflow: hidden;
    overflow-wrap: normal;
    text-overflow: ellipsis;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='multi']) > :not([data-slot='kv-row']),
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='note']) > :not([data-slot='kv-row']) {
    max-width: 100%;
    text-align: start;
    white-space: normal;
    overflow: visible;
    overflow-wrap: anywhere;
    text-overflow: clip;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='metric']) > :not([data-slot='kv-row']),
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='metric-wide']) > :not([data-slot='kv-row']),
  [data-stack-table] :deep([data-slot='table-cell'][data-col-display='mono']) > :not([data-slot='kv-row']) {
    max-width: 100%;
    text-align: start;
    white-space: nowrap;
    overflow: hidden;
    overflow-wrap: normal;
    text-overflow: ellipsis;
  }

  /* THORIUM_V1 D5(TF-01,第八十九次业主令⑥):`.flex` 通配**排除 reka 控件根**。
     病灶 = 勾选格内的 `CheckboxRoot`(类串含 `flex` + `size-4`)被本规则吃进
     `width:100%;min-width:0` ⇒ basis 循环(cell content = cb = 100% of cell)
     塌成 border 合计 **2×16px 竖条** —— 取证册 TF-01「图标前的莫名其妙的竖线」
     真身(users×6 / models×11 / identification×19);`SwitchRoot` 同险。
     控件自身定宽(八型 `control = 控件自身定宽`),禁值轨 100% 通配吃进。 */
  [data-stack-table] :deep([data-slot='table-cell']) > .flex:not([data-slot='checkbox']):not([data-slot='switch']) {
    width: 100%;
    min-width: 0;
  }

  [data-stack-table] :deep([data-slot='table-cell']) .truncate {
    text-align: start;
  }

  /* 行内 KvRow（少数列表格）仍按「名 + 值」两条；标签已在 KvRow 自身。 */
  [data-stack-table] :deep([data-slot='table-cell']) > [data-slot='kv-row'] {
    flex: 1 1 100%;
    min-width: 0;
  }

  [data-stack-table] :deep([data-slot='table-cell']:has(> [data-slot='kv-row'])) {
    flex: 1 1 100%;
    align-items: stretch;
    order: 3;
  }

  /* 首内容格若是 KvRow 载体（UsersPanel 身份列）仍归首行身份头，不落指标行。 */
  [data-stack-table] :deep([data-slot='table-row'] > [data-slot='table-cell']:first-child:has(> [data-slot='kv-row'])),
  [data-stack-table] :deep([data-slot='table-row'] > [data-col-check] + [data-slot='table-cell']:has(> [data-slot='kv-row'])) {
    flex: 1 1 0;
    order: 1;
    min-width: 0;
  }

  [data-stack-table] :deep([data-slot='table-row'] > [data-slot='table-cell']:first-child:has(> [data-slot='kv-row']))::before,
  [data-stack-table] :deep([data-slot='table-row'] > [data-col-check] + [data-slot='table-cell']:has(> [data-slot='kv-row']))::before {
    display: none;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-align='right']),
  [data-stack-table] :deep([data-slot='table-cell'][data-col-align='end']) {
    align-items: flex-end;
    text-align: end;
  }

  [data-stack-table] :deep([data-slot='table-cell'][data-col-align='center']) {
    align-items: center;
    text-align: center;
  }
}

@container stack-table (width >= 46rem) {
  [data-stack-table] :deep([data-slot='table-cell']) .kv-label {
    display: none;
  }

  /* CHROMA D2 → **CHROMIUM_V1 C-1 收窄**:原规则是「整行末列贴右」(利用右侧空白),
     业主第三十一次后令 R6「表格所有文本一律左对齐」把该规则**限定到行尾归位带**:
     只有 `data-col-action`(操作列 = 纯图标,无文本方向)仍贴右 —— 它是版面通则
     (V38「行尾列归位」),不是文本对齐。文本末列(徽标/备注/时间)随之左贴 ⇒
     整表右缘出现自然参差,这是左对齐表格的**固有形态**,不是空白带缺陷。
     th 与 td 同吃本规则(`syncColumns` 给两侧写同一属性)⇒ `m01 [vii]` 不破。 */
  [data-stack-table] :deep([data-col-action]) {
    text-align: end;
  }

  /* EUROPIUM_V1 D6(第六十一次业主令④):稠密台账的**独立横滚**。
     POLONIUM_V1 D3(第七十二次业主令②):表宽下限**不再写 px 魔数** ——
     旧值 1560 是 11 列时代的常量,PLUMBUM D3 把模型列加宽到 288 后未同步,
     残差列(端点/IP)被压到 44px(CW-01/CW-02)。现行值 = Σ 十列 `COL_MD_PX`
     (单一事实源 = `columns.ts::REQUEST_LEDGER_MIN_PX`,由 `metrics.spec` 与页面档位序对账)
     ⇒ 加宽任何一列都会**同源地**抬高下限,不再挤压邻列。 */
  [data-stack-table][data-wide-scroll] :deep([data-slot='table']) {
    min-width: var(--stack-table-min-px, 0px);
  }


  /* CHROMA D3(业主要求③「表格内容文本要左对齐」)· **仅宽档**(CAESIUM D3/V48 收窄):
     宽档格内的 KvRow 值轨不右贴 —— 同列表头已命名,把值推到格右缘等于让内容离开它的标签
     (业主判「严重不符合规范」)。修在**取值轨**这一处而非逐页 class:
     宽档该表的右贴唯一来源就是 `KvRow.vue` 的 `justify-end`(UsersPage 零数值列)。
     ⚠ 本条原落在两个 `@container` 之外 ⇒ 卡片档一并生效 = 要求③「值置右」的第二害
     (UsersPage/MailSendersCard/UserProfilePage 的格内 KvRow 移动端左贴)。
     非表格语境(详情弹窗 / 设置卡)的 KvRow 不在本宿主下 ⇒ STRATUM ⑧「键左值右」维持。 */
  [data-stack-table] :deep([data-slot='table-cell']) .kv-value {
    justify-content: flex-start;
  }

  /* ── FERRUM_V1 D1（第八十次业主令①，ADR-FR-01/02）→ ZINC_V1 D1（v3.1，ADR-ZN-01）：
        列宽 = 运行期内容水线 ──
     宽度事实只有一处：`syncColumns()` → `applyColumnWidths()`（`lib/colWidth.ts` 的纯函数
     产出），落点为**同点双写**的 `--col-w`(px,事实载体) + `--col-pct`(百分比,渲染载体)。
     本规则**在未分层的组件样式里**，按 CSS 级联优先于 Tailwind utilities（同文件上方
     「卡片档覆盖工具类」的既有注释）⇒ 调用点的 `@min-stack:w-*` 由「渲染目标」降格为
     「截断上界」，不再决定渲染宽。未派生到的格回落 `--col-w`/`auto`（骨架首帧 = 声明上界，不闪）。

     **富余的去处（旧「吸收列」与旧「均摊腿」均已物理退役，v3.1）**：Σ`--col-w` 恒 =
     `max(Σ基宽, 容器宽)`（`distributeSurplus`：`R = slack` **全数落末列** = 表尾留白带）
     ⇒ `table-fixed` 没有任何富余可被浏览器**按比例摊派**（CHROMA D2 实测 176 → 255px 的
     病灶根因），**中间列**相邻内容墨距因此恒 ∈ `[COL_GAP_MIN_PX, COL_GAP_MAX_PX]`
     = `[16, 19]`，与容器宽无关（INV-ZN-01 ③）。
     稳态下 `--col-pct` 折算值 ≡ `--col-w`（容器 = 计划目标和）；宽度过渡期由百分比
     自行随容器折算 ⇒ 任意帧不产生表体横滚（m01 动画臂逐帧判据）。 */
  [data-stack-table] :deep([data-slot='table-head']),
  [data-stack-table] :deep([data-slot='table-cell']) {
    /* 渲染宽吃 `--col-pct`（百分比,与容器**同一次布局**折算 ⇒ 过渡态零一步落后）;
       无百分比时回落 `--col-w`(px；门禁夹具/未派生面走此路)。两值同点派生,零漂移。 */
    width: var(--col-pct, var(--col-w, auto));
  }
}

/* 仅卡片档：secondary 默认折叠；主屏列（金额/状态/操作）不标 secondary。 */
.stack-more {
  display: none;
  margin-block-end: 0.5rem;
}

@container (width < 46rem) {
  .stack-more {
    display: inline-flex;
  }

  [data-stack-table]:not([data-show-secondary]) [data-col-priority='secondary'] {
    display: none;
  }
}
</style>
