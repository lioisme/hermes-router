/**
 * 列宽标准 **v5** 门禁（FERRUM V1 立 v3；ZINC V1 改判 v3.1；BROMINE V1 D1 改判 v4；
 * **UNTRITRIUM 批3 C3 令⑨ 改判 v5**：具名控件列表头墨宽参与取大）。
 *
 * 判据对象 = `lib/colWidth.ts` 的纯函数（列宽派生的**唯一实现位**）。
 * AC-02/AC-03 的黄金向量钉死 INV-BR-01：
 *  ① data 列宽 = max(表头墨宽, 值墨宽, 56) + 2×cellPadding + ε；
 *  ② 富余**只在 data 列间均分**（余数按列序 +1）；控件列（check/state/action）零富余；
 *  ③ 操作列 = 实测控件簇墨宽 + 内边距（More 48 / Switch+More 88 / 三按钮 120）；
 *  ④ Σwidth ≡ max(Σbase, 容器宽)；`tailBandPx` / `stretchPx` 源码零命中。
 */
import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import {
  COL_GAP_EPSILON_PX,
  COL_GAP_MAX_PX,
  COL_GAP_MIN_PX,
  COL_MIN_CONTENT_PX,
  COL_WIDTH_EPSILON_PX,
  TAILWIND_SPACING_PX,
  contentGapPx,
  contentRequirementPx,
  declaredWidthPx,
  distributeShare,
  isControlKind,
  planBaseTotalPx,
  planColumnWidths,
  type ColumnMeasureInput,
  type ColumnWidthPlan,
  type InkMeasure,
} from '@/lib/colWidth'

/** 假测量：按「每字符 8px」的线性模型，便于手算期望值（与真实字体无关，测的是派生逻辑）。 */
const fakeMeasure: InkMeasure = text => text.length * 8

const PAD = COL_GAP_MIN_PX
const EPS = COL_WIDTH_EPSILON_PX
const FLOOR = COL_MIN_CONTENT_PX

const input = (over: Partial<ColumnMeasureInput> = {}): ColumnMeasureInput => ({
  headerText: '名称',
  className: 'w-32 @min-stack:w-40',
  padXPx: PAD,
  font: '500 14px Inter',
  kind: 'data',
  ...over,
})

/** 判据口径的「内容墨距」——与 e2e 探针同式。 */
function judgedGap(
  plan: ColumnWidthPlan,
  headerInk: number,
  rawValueInk: number,
  named: boolean,
): number {
  const visibleValue = Math.min(rawValueInk, Math.max(plan.widthPx - PAD, 0))
  return contentGapPx(plan, contentRequirementPx(headerInk, visibleValue, named))
}

describe('间距区间常量 · v4 单源', () => {
  it('上界 = 下界 + 容差；容差 = 测量误差 ε + 取整 1px', () => {
    expect(COL_GAP_MIN_PX).toBe(PAD)
    expect(COL_GAP_EPSILON_PX).toBe(COL_WIDTH_EPSILON_PX + 1)
    expect(COL_GAP_MAX_PX).toBe(COL_GAP_MIN_PX + COL_GAP_EPSILON_PX)
    expect(COL_GAP_MIN_PX).toBe(16)
  })

  it('控件列判定：data 之外全部零富余', () => {
    expect(isControlKind('data')).toBe(false)
    expect(isControlKind('check')).toBe(true)
    expect(isControlKind('state')).toBe(true)
    expect(isControlKind('action')).toBe(true)
  })
})

describe('declaredWidthPx · 只认截断上界的字面量形态', () => {
  it('容器档 w-<n> / min-w-<n> → n × 4px', () => {
    expect(declaredWidthPx('w-32 @min-stack:w-40')).toBe(40 * TAILWIND_SPACING_PX)
    expect(declaredWidthPx('@min-stack:w-44 truncate')).toBe(176)
    expect(declaredWidthPx('w-32 @min-stack:w-auto @min-stack:min-w-56')).toBe(224)
  })

  it('无容器档时回落基础档', () => {
    expect(declaredWidthPx('w-24')).toBe(96)
    expect(declaredWidthPx('min-w-12')).toBe(48)
  })

  it('非数值形态不参与', () => {
    expect(declaredWidthPx('@min-stack:w-auto')).toBe(0)
    expect(declaredWidthPx('w-full')).toBe(0)
    expect(declaredWidthPx('w-fit')).toBe(0)
    expect(declaredWidthPx('')).toBe(0)
  })
})

describe('colWidth v5 黄金向量 · G1 data 列停在内容下界', () => {
  it('max(表头, 值, 56) + 2×cellPadding + ε', () => {
    const plan = planColumnWidths([input({ headerText: 'IP', className: '@min-stack:w-32', valueInkPx: 8 })], fakeMeasure)
    expect(plan[0]!.basePx).toBe(FLOOR + PAD + EPS)
    expect(plan[0]!.widthPx).toBe(FLOOR + PAD + EPS)
    expect(plan[0]!.sharePx).toBe(0)
    expect(plan[0]!.kind).toBe('data')
  })

  it('长表头自动加宽且不受上界压低', () => {
    const plan = planColumnWidths([input({ headerText: 'x'.repeat(22) })], fakeMeasure)
    expect(plan[0]!.basePx).toBe(176 + PAD + EPS)
  })

  it('量不出墨宽时退化为内容下界，不塌缩', () => {
    const plan = planColumnWidths([input({ headerText: '模型' }), input({ headerText: '统计' })], () => 0)
    expect(plan[0]!.basePx).toBe(FLOOR + PAD + EPS)
    expect(plan[1]!.basePx).toBe(FLOOR + PAD + EPS)
  })
})

describe('colWidth v5 黄金向量 · G2 富余只在 data 列均分', () => {
  const dataInputs = ['IP', '时间', '状态'].map(h =>
    input({ headerText: h, className: '@min-stack:w-32', valueInkPx: 8, kind: 'data' }))

  it('三 data 列 base 74，容器 300 ⇒ slack 78 ⇒ 每列 +26', () => {
    const plan = planColumnWidths(dataInputs, fakeMeasure, 300)
    expect(plan.map(c => c.basePx)).toEqual([74, 74, 74])
    expect(plan.map(c => c.sharePx)).toEqual([26, 26, 26])
    expect(plan.map(c => c.widthPx)).toEqual([100, 100, 100])
    expect(planBaseTotalPx(plan)).toBe(222)
  })

  it('余数按列序 +1 ⇒ Σ 精确等于容器宽', () => {
    const plan = planColumnWidths(dataInputs, fakeMeasure, 301)
    expect(plan.map(c => c.sharePx)).toEqual([27, 26, 26])
    expect(plan.reduce((s, c) => s + c.widthPx, 0)).toBe(301)
  })

  it('窄容器 slack ≤ 0 ⇒ 零分配，表宽 = Σbase', () => {
    const plan = planColumnWidths(dataInputs, fakeMeasure, 100)
    expect(plan.map(c => c.sharePx)).toEqual([0, 0, 0])
    expect(plan.reduce((s, c) => s + c.widthPx, 0)).toBe(222)
  })

  it('空计划 / 无容器信息 ⇒ 零分配', () => {
    expect(planColumnWidths([], fakeMeasure, 900)).toEqual([])
    expect(distributeShare([], [], 900)).toEqual([])
    expect(distributeShare([100, 100], ['data', 'data'], 0)).toEqual([0, 0])
  })
})

describe('colWidth v5 黄金向量 · G3 控件列零富余', () => {
  const mixed = [
    input({ headerText: '', className: 'w-10 @min-stack:w-12', kind: 'check' }),
    input({ headerText: '模型', className: '@min-stack:w-72', valueInkPx: 150, kind: 'data' }),
    input({ headerText: '状态', className: 'w-12 @min-stack:w-16', kind: 'state', valueInkPx: 32 }),
    input({ headerText: '', className: 'w-20 @min-stack:w-32', kind: 'action', valueInkPx: 32 }),
  ]

  it('check 48 / state 48 / action 48；富余全给 data（v5 令⑨重算：state 表头墨 16+pad+ε=34 < 控件几何 48，期望不变）', () => {
    const plan = planColumnWidths(mixed, fakeMeasure, 600)
    expect(plan.map(c => c.basePx)).toEqual([48, 168, 48, 48])
    expect(plan.map(c => c.sharePx)).toEqual([0, 288, 0, 0])
    expect(plan.map(c => c.kind)).toEqual(['check', 'data', 'state', 'action'])
    expect(plan[1]!.widthPx).toBe(456)
  })

  it('操作列按实测控件簇：More 48 / Switch+More 88 / 三按钮 120', () => {
    const more = planColumnWidths([input({ headerText: '', kind: 'action', valueInkPx: 32 })], fakeMeasure)[0]!
    const switchMore = planColumnWidths([input({ headerText: '', kind: 'action', valueInkPx: 72 })], fakeMeasure)[0]!
    const three = planColumnWidths([input({ headerText: '', kind: 'action', valueInkPx: 104 })], fakeMeasure)[0]!
    expect(more.basePx).toBe(48)
    expect(switchMore.basePx).toBe(88)
    expect(three.basePx).toBe(120)
    expect(three.basePx).toBeLessThanOrEqual(140)
  })

  it('控件列量不出值墨宽 ⇒ 回落声明宽（首帧/jsdom）；零表头/量不出表头时同样不塌缩为 0', () => {
    const [state] = planColumnWidths([input({ headerText: '状态', className: 'w-12 @min-stack:w-16', kind: 'state' })], fakeMeasure)
    expect(state!.basePx).toBe(64)
    const [check] = planColumnWidths([input({ headerText: '', className: 'w-10 @min-stack:w-12', kind: 'check' })], fakeMeasure)
    expect(check!.basePx).toBe(48)
    // 表头墨宽量不出(jsdom) ⇒ 表头侧退化为 pad+ε，声明档兜底语义不变（令⑨）
    const [unmeasured] = planColumnWidths([input({ headerText: '状态', className: 'w-12 @min-stack:w-16', kind: 'state' })], () => 0)
    expect(unmeasured!.basePx).toBe(64)
  })

  it('WO-154 令④：控件列量到 Select 触发器整盒 ⇒ 列宽随声明档（防塌到表头墨宽）', () => {
    // 触发器盒 = 144 列内容盒 128（左右各 8）；几何 = 128 + pad = 144 ⇒ 不再被
    // 表头墨宽（≈42+pad+ε）压低（旧形只量到 Chevron 16 ⇒ 列塌到 60 并截断）。
    const [vis] = planColumnWidths(
      [input({ headerText: '可见性', className: 'w-36 @min-stack:w-36', kind: 'state', valueInkPx: 128 })],
      fakeMeasure,
    )
    expect(vis!.basePx).toBe(144)
  })

  it('具名控件列：表头墨宽参与取大且不受声明上界压低（令⑨；ProvidersPage「对外开放」pt 语截断回归）', () => {
    const plan = planColumnWidths([input({ headerText: 'Acesso público', className: 'w-12 @min-stack:w-16', kind: 'state' })], fakeMeasure)
    expect(plan[0]!.basePx).toBe(112 + PAD + EPS)
    expect(plan[0]!.basePx).toBeGreaterThan(64)
  })

  it('短表头不吃 56 内容下界：「状态」墨宽 28+pad 低于声明档 ⇒ 仍 64，不无谓加宽（令⑨）', () => {
    const plan = planColumnWidths([input({ headerText: '状态', className: 'w-12 @min-stack:w-16', kind: 'state' })], () => 28)
    expect(plan[0]!.basePx).toBe(64)
  })
})

describe('colWidth v5 黄金向量 · G4 上界只压值侧', () => {
  it('pt 长表头 > 上界 ⇒ 基宽由表头侧给出；值侧仍被上界截断', () => {
    const plan = planColumnWidths([input({ headerText: 'x'.repeat(19), className: '@min-stack:w-28', valueInkPx: 300 })], fakeMeasure)
    expect(plan[0]!.basePx).toBe(152 + PAD + EPS)
  })

  it('长值窄容器：上界截断 + 零富余 + 下界不破', () => {
    const inputs = [
      input({ headerText: '模型', className: '@min-stack:w-72', valueInkPx: 400 }),
      input({ headerText: 'IP', className: '@min-stack:w-32', valueInkPx: 103 }),
    ]
    const plan = planColumnWidths(inputs, fakeMeasure, 200)
    expect(plan[0]!.basePx).toBe(288)
    expect(plan[1]!.basePx).toBe(121)
    expect(plan.map(c => c.sharePx)).toEqual([0, 0])
    expect(judgedGap(plan[0]!, 16, 400, true)).toBe(PAD)
  })
})

describe('colWidth v4 · AC-02 负控：控件列吃富余 ⇒ 判据必红', () => {
  it('把操作列人为喂 share 后，控件列零富余断言失败（不是恒真）', () => {
    const plan = planColumnWidths([
      input({ headerText: '模型', className: '@min-stack:w-72', valueInkPx: 150 }),
      input({ headerText: '', kind: 'action', valueInkPx: 32 }),
    ], fakeMeasure, 600)
    const tampered = plan.map((c, i) => (i === 1 ? { ...c, sharePx: 100, widthPx: c.widthPx + 100 } : c))
    expect(tampered.filter(c => c.kind === 'action').every(c => c.sharePx === 0)).toBe(false)
  })

  it('尾带载体源码零命中（v4 负控：回潮必红）', () => {
    const src = readFileSync(resolve(process.cwd(), 'src/lib/colWidth.ts'), 'utf8')
      .replace(/\/\*[\s\S]*?\*\//g, ' ')
      .replace(/(^|[\s;{])[/]{2}[^\n]*/g, '$1')
    expect(src).not.toMatch(/\btailBandPx\b/)
    expect(src).not.toMatch(/\bstretchPx\b/)
    expect(src).not.toMatch(/STRETCH_MAX_PX/)
    expect(src).toContain('distributeShare')
  })
})
