/**
 * 列宽标准 **v5** —— **唯一实现位**（FERRUM_V1 D1 立 v3；ZINC_V1 D1 改判 v3.1；
 * BROMINE_V1 D1 改判 v4，第八十二次业主令③④；**UNTRITRIUM 批3 C3(令⑨) 改判 v5**：
 * 具名控件列表头墨宽参与取大；ADR-BR-01/02/07）。
 *
 * ## v3.1 → v4 改判理由（为什么「尾带」必须退役）
 *
 * v3.1 把容器富余 `slack` **全数**落末列（表尾留白带），而末列恰好是操作列：
 * 宽屏下数据列停在内容水线、操作列吃掉全部富余 ⇒ 数据挤左、按钮钉最右、中间巨 void
 * （审计 BR-04/BR-17）。业主令④ 的主诉正是这条「右侧大量留白」。
 *
 * ## 现行标准（INV-BR-01）
 *
 * ```
 *  base_i   = max(表头墨宽, 值墨宽, 内容下界 56) + 2×cellPadding + ε   // data
 *  control  = check / state / action（控件列，零富余；具名 state/action 叠加表头墨宽侧）
 *  slack    = max(0, floor(容器宽) − Σbase)
 *  share    = data 列数 ? floor(slack / data 列数) : 0
 *  rem      = slack − share × data 列数
 *  width_i  = base_i + (kind=data ? share + (data 序号 < rem ? 1 : 0) : 0)
 * ```
 *
 *  * **富余只给 data 列**（勾选/状态/操作列零富余）—— 控件列宽由控件几何派生，
 *    不随容器膨胀；操作列 = 实测控件簇墨宽 + 内边距（`action` 不再固定 128）。
 *  * 余数按 data 列序 +1 ⇒ `Σwidth ≡ max(Σbase, 容器宽)`，`table-fixed` 无任何富余
 *    可被浏览器**按比例摊派**。
 *  * `tailBandPx` / `stretchPx` / `STRETCH_MAX_PX` **物理退役**；判据件按源码零命中断言。
 *  * 单列表 / 空表 / 窄容器：`slack ≤ 0` ⇒ 不分配，表宽 = Σbase。
 *
 * `kind` 由 `StackTable` 从真实表头派生（勾选列 = 首列表头含 Checkbox；操作列 =
 * 末列空表头；状态列 = 具名且声明宽 ≤ 64 → `COL.state` 档）。本模块只消费 kind，
 * 不认识任何具体指标（业主令②「禁止对某个指标、表头定制」）。
 *
 * 判据：`column_slack.mjs`（v4 标准在册 + 零尾带负控）· 本文件单测（黄金向量）·
 * e2e `t04`（几何）与 `j19`/`m01`（墨距/零溢出）。
 */

/** Tailwind 间距刻度：`w-<n>` = n × 0.25rem = n × 4px（根字号 16px 下的 Tailwind v4 口径）。 */
export const TAILWIND_SPACING_PX = 4

/**
 * 列宽容差（px）。Canvas `measureText` 与真实布局在**可变字体 + `font-feature-settings`**
 * 下可能有亚像素差（实测 ≤1px）⇒ 给 2px 硬余量，保证「测出来刚好」时不会真被裁掉。
 * 这不是「放宽阈值」：列头裁切的判据仍是 0 容差（e2e），此处只是把测量误差吸收掉。
 */
export const COL_WIDTH_EPSILON_PX = 2

/** 任何**有表头**的列的**可见地板**（px）：低于此宽度值轨会被压到看不见（审计 PB-50 风险①）。 */
export const COL_MIN_CONTENT_PX = 56

/**
 * 控件列的最小内容间距（px）—— **单源**（ZINC_V1 D1；审计 ZN-03）。
 *
 * 值 = `2 × cellPadding`：基元 `TableCell`/`TableHead` 的 `px-2`（8px/侧）合计 16px。
 * v4 起它是**零富余列**（勾选/状态/操作）的墨距口径；data 列因吃均分富余而可能更大。
 */
export const COL_GAP_MIN_PX = 16

/**
 * 墨距区间的**总容差**（px）—— 不是「可调范围」，是两枚可复算的量化误差之和：
 *  * `COL_WIDTH_EPSILON_PX`(2)：canvas 测量与真实布局的亚像素差；
 *  * `+1`：`Math.ceil` 取整最多把墨距抬 1px。
 */
export const COL_GAP_EPSILON_PX = COL_WIDTH_EPSILON_PX + 1

/** 控件列相邻内容墨距的上界（px）= `[16, 19]`；data 列不适用（吃 share）。 */
export const COL_GAP_MAX_PX = COL_GAP_MIN_PX + COL_GAP_EPSILON_PX

/**
 * 列角色。`check` / `state` / `action` = 控件列（零富余）；`data` = 数据列（吃 share）。
 *
 * 状态列必须**紧邻**操作列（INV-BR-02）；本枚举只描述宽度角色，不描述列序。
 */
export type ColumnKind = 'data' | 'check' | 'state' | 'action'

/** 一个列的测量输入（全部由 `StackTable` 从真实 DOM 读出，调用点不参与）。 */
export interface ColumnMeasureInput {
  /** 该列表头文本（当前语言；`StackTable.syncColumns()` 已在读同一份） */
  readonly headerText: string
  /** 该列表头/单元格的 class 串（只用来读「截断上界」，即 v2 的声明宽） */
  readonly className: string
  /** 该列实测左右内边距之和（px；基元基线 `px-2` ⇒ 16） */
  readonly padXPx: number
  /** 该列实测 CSS font 简写串（交给 measure 用同一字体量，避免「量错字体」复发） */
  readonly font: string
  /**
   * 该列**实测值墨宽**（px）—— 控件列由控件几何派生宽度；data 列只压值侧。
   * 量不出（jsdom 无布局）时缺省 0 ⇒ 退化为声明宽（控件）/ 内容下界（data）。
   */
  readonly valueInkPx?: number
  /** 列角色（v4）；缺省 `data`。 */
  readonly kind?: ColumnKind
}

/**
 * 单列的派生结果（v4）。
 *
 * `tailBandPx` / `stretchPx` **物理退役**：留字段就是留一条「某一列可以吃全部富余」
 * 的合法形状。`sharePx` 只对 data 列可能 > 0。
 */
export interface ColumnWidthPlan {
  /** 基宽（px）= 内容需求 + 2×cellPadding + ε（data）或控件几何（control） */
  readonly basePx: number
  /** 渲染宽（px）= `basePx` + data share */
  readonly widthPx: number
  /** 本列吃到的富余（px；control 恒 0） */
  readonly sharePx: number
  /** 本列角色（判据/e2e 读它，不读类名） */
  readonly kind: ColumnKind
}

/** 列宽测量函数（注入以便单测；返回 px，量不出时返回 0 = 退化为「只吃声明地板」）。 */
export type InkMeasure = (text: string, font: string) => number

/** 是否为控件列（零富余）。 */
export function isControlKind(kind: ColumnKind): boolean {
  return kind !== 'data'
}

/**
 * 从 class 串取「截断上界」（px）—— 只压**值侧**，不再当渲染目标。
 *
 * 认两类字面量，二者取大：
 *  * `@min-stack:w-<n>` —— 定宽档（`fixed` / 有界档）：该列的**值域**上限；
 *  * `@min-stack:min-w-<n>` —— 弹性档（`fit:'flex'` 的截断上界）。
 * 两者都不在时回落到基础档（卡片档用的 `w-<n>`，无容器前缀）——保证「量不到容器档」时
 * 仍有上界，而不是 0（0 = 无上界）。
 */
export function declaredWidthPx(className: string): number {
  const numeric = (pattern: RegExp): number => {
    let best = 0
    for (const m of className.matchAll(pattern)) {
      const n = Number(m[1])
      if (Number.isFinite(n)) best = Math.max(best, n)
    }
    return best
  }
  const container = Math.max(
    numeric(/@min-stack:w-(\d+)(?![.\d])/g),
    numeric(/@min-stack:min-w-(\d+)(?![.\d])/g),
  )
  const base = container > 0
    ? 0
    : Math.max(numeric(/(?:^|\s)w-(\d+)(?![.\d])/g), numeric(/(?:^|\s)min-w-(\d+)(?![.\d])/g))
  return (container || base) * TAILWIND_SPACING_PX
}

/**
 * 单列**基宽**（INV-BR-01，纯函数）。
 *
 *  * data：`max(表头侧, 值侧)`；表头侧不受声明上界压低（表头无省略载体），
 *    值侧 = `min(max(值墨宽, 56) + pad + ε, 截断上界)`。
 *  * check：声明宽即控件几何（48；零表头零值域）。
 *  * state / action：**实测控件簇墨宽 + 内边距**（零 ε）；量不出时回落到声明宽
 *    （首帧/骨架/jsdom）。操作列不再固定 128px —— 单枚「更多」= 32 + 16 = 48。
 *  * state / action 具名列：**表头墨宽参与取大**（v5 令⑨：`表头墨宽 + pad + ε`）——
 *    表头无省略载体 ⇒ 不受声明上界压低；不吃 56 内容下界（短表头仍由声明/几何档承担）。
 */
export function baseColumnWidthPx(input: ColumnMeasureInput, measure: InkMeasure): number {
  const kind = input.kind ?? 'data'
  const hasHeader = input.headerText.trim().length > 0
  const declared = declaredWidthPx(input.className)
  const valueInk = Math.max(0, input.valueInkPx ?? 0)
  if (kind === 'check') {
    return declared > 0 ? declared : Math.ceil(valueInk + input.padXPx)
  }
  if (kind === 'state' || kind === 'action') {
    // v5 令⑨:具名列的表头墨宽参与取大(表头无省略载体,不受 declared 压低;
    // 不吃 56 下界 —— 短表头仍由声明/几何档承担,防全站控制列无谓加宽)。
    const headerSide = hasHeader
      ? Math.ceil(Math.max(0, measure(input.headerText, input.font) || 0) + input.padXPx + COL_WIDTH_EPSILON_PX)
      : 0
    if (valueInk > 0) {
      const geometry = Math.ceil(valueInk + input.padXPx)
      // 单枚 icon-sm = 32；零值墨的退化路径不把控件列压到不可点击。
      return Math.max(geometry, Math.ceil(32 + input.padXPx), headerSide)
    }
    return Math.max(declared > 0 ? declared : Math.ceil(32 + input.padXPx), headerSide)
  }
  if (!hasHeader) {
    // 零 kind 的旧调用点（无名列）按控件几何退化（保持向后兼容）。
    return declared > 0 ? declared : Math.ceil(valueInk + input.padXPx + COL_WIDTH_EPSILON_PX)
  }
  const headerInk = Math.max(0, measure(input.headerText, input.font) || 0)
  const fromHeader = Math.max(headerInk, COL_MIN_CONTENT_PX) + input.padXPx + COL_WIDTH_EPSILON_PX
  const fromValue = Math.max(valueInk, COL_MIN_CONTENT_PX) + input.padXPx + COL_WIDTH_EPSILON_PX
  const valueSide = declared > 0 ? Math.min(fromValue, declared) : fromValue
  return Math.ceil(Math.max(fromHeader, valueSide))
}

/**
 * 富余分配（纯函数，**v4**）：`slack = max(0, round(容器宽) − Σ基宽)`
 * **只在 data 列间均分**；余数按 data 列序 +1；控件列恒 0。
 *
 * 返回与 `kinds` 等长的 share 数组（不是 `{tailBandPx}` —— 尾带载体已物理退役）。
 */
export function distributeShare(
  baseWidths: readonly number[],
  kinds: readonly ColumnKind[],
  containerPx: number,
): number[] {
  const n = baseWidths.length
  const shares = new Array<number>(n).fill(0)
  if (n === 0 || !Number.isFinite(containerPx) || containerPx <= 0) return shares
  const dataIdx = kinds
    .map((kind, i) => (kind === 'data' ? i : -1))
    .filter(i => i >= 0)
  if (dataIdx.length === 0) return shares
  const sum = baseWidths.reduce((acc, w) => acc + w, 0)
  const slack = Math.max(0, Math.round(containerPx) - sum)
  if (slack === 0) return shares
  const share = Math.floor(slack / dataIdx.length)
  let rem = slack - share * dataIdx.length
  for (const i of dataIdx) {
    shares[i] = share + (rem > 0 ? 1 : 0)
    if (rem > 0) rem -= 1
  }
  return shares
}

/**
 * 派生整表的列宽计划（纯函数）。
 *
 * `containerPx` = 表格宿主内容宽（`StackTable` 传 `table-container` 的 clientWidth；
 * 省略/0 = 无容器信息 ⇒ 不分配）。分配律：Σ`widthPx` ≡
 * `max(Σbase, 容器宽)` ⇒ `table-fixed` 无任何富余可被浏览器按比例摊派。
 */
export function planColumnWidths(
  inputs: readonly ColumnMeasureInput[],
  measure: InkMeasure,
  containerPx = 0,
): ColumnWidthPlan[] {
  if (inputs.length === 0) return []
  const kinds = inputs.map(input => input.kind ?? 'data')
  const baseWidths = inputs.map(input => baseColumnWidthPx(input, measure))
  const shares = distributeShare(baseWidths, kinds, containerPx)
  return baseWidths.map((basePx, i) => ({
    basePx,
    widthPx: basePx + (shares[i] ?? 0),
    sharePx: shares[i] ?? 0,
    kind: kinds[i] ?? 'data',
  }))
}

/** 表宽下限（px）= Σ 基宽（**不含**富余）。`wide-scroll` 表用它当 `min-width`。 */
export function planBaseTotalPx(plan: readonly ColumnWidthPlan[]): number {
  return plan.reduce((sum, column) => sum + column.basePx, 0)
}

/**
 * 列的**内容需求**（px）—— 判据的纯函数口径，与基宽公式同一输入面：
 * `max(表头墨宽, 值墨宽, 内容下界)`；无名控件列不吃内容下界。
 */
export function contentRequirementPx(headerInkPx: number, valueInkPx: number, named: boolean): number {
  const ink = Math.max(headerInkPx, valueInkPx)
  return named ? Math.max(ink, COL_MIN_CONTENT_PX) : ink
}

/**
 * 相邻两列**内容墨距**（px）= 列 i 的「列宽 − 内容需求」。
 *
 * v4：data 列的墨距 = 基宽余量 + share（可随容器变宽）；控件列零 share
 * ⇒ 墨距仍落在 `[16, 19]`。
 */
export function contentGapPx(plan: ColumnWidthPlan, requirementPx: number): number {
  return plan.widthPx - requirementPx
}
