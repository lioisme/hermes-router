import { afterEach, describe, expect, it, vi } from 'vitest'
import { type VueWrapper } from '@vue/test-utils'
import type { Component } from 'vue'
import { mountInHost } from '@/tests/host'
import TokenUsageCell from '@/components/app/TokenUsageCell.vue'
import LatencyCell from '@/components/app/LatencyCell.vue'
import AmountPair from '@/components/app/AmountPair.vue'
import { t } from '@/locales'
import { formatNumber, formatUsd } from '@/lib/money'
import { formatQty } from '@/lib/number'
import { formatLatency } from '@/lib/format'
import { TOKEN_SERIES } from '@/lib/domain/trend'
import { TOOLTIP_DELAY_MS } from '@/lib/float'

/**
 * OBSIDIAN_V2 D2/D3/D9(业主要求②③④⑪):表内指标单元格的**内容契约**。
 *
 * 判据 = 业主可见结果,不是组件名存在性:
 *  - Token 单元格列内只有一个值,展开后的行集与折线 Tooltip **同一份定义**
 *    (`TOKEN_SERIES`)⇒ 标签逐字相同、取值同口径、行数同集;
 *  - 延迟单元格列内只显延迟,展开 = 延迟 + 首字 + 耗时**三行**(OSMIUM_V1 D10:
 *    三名三值,一一对应 `latency_ms`/`ttft_ms`/`duration_ms`),每行恰为「标签 + 数值」
 *    两段(旧「从…起至…」式机制旁白若回潮,段数即 ≠2 ⇒ 本用例红);
 *  - 浮层宿主由 AppTooltip 单点提供(要求⑪)。**STACK_V1 QG-03 起本 spec 先真开浮层再读**:
 *    旧形态靠 `tests/setup.ts` 的 passthrough 桩让内容「恒在 DOM」,于是断的是桩而不是件;
 *    现挂真 Provider(同 App.vue 延迟常量)+ 真 reka 件,悬停过 `TOOLTIP_DELAY_MS` 后
 *    内容才存在 ⇒ 这里锁内容契约,同时**顺带把开合这条腿也证在了单测层**(e2e `t01` 仍跑
 *    真机触屏行为,两层不互相替代)。
 */

let wrappers: VueWrapper[] = []

/** 挂载并**真的把浮层开出来**(桌面腿 = `pointermove` + provider 延迟,见 reka TooltipTrigger) */
async function mountAt(component: Component, props: Record<string, unknown>): Promise<VueWrapper> {
  vi.useFakeTimers()
  const wrapper = mountInHost(component, { props })
  wrappers.push(wrapper)
  const trigger = wrapper.find('[data-slot="tooltip-trigger"]')
  expect(trigger.exists(), '单元格必须自带浮层触发锚点(AppTooltip)').toBe(true)
  await trigger.trigger('pointermove', { pointerType: 'mouse' })
  await vi.advanceTimersByTimeAsync(TOOLTIP_DELAY_MS + 10)
  vi.useRealTimers()
  return wrapper
}

/**
 * 浮层正文行 = `标签|数值` 两段串。
 * 宿主取最后一个(同一 tick 内多次 mount 时,前一个已由 afterEach 卸载);
 * `v-show` 隐藏的维度行(该表无首 Token)按显示态筛除 = 业主实际所见。
 */
function tipRows(): string[] {
  const nodes = [...document.body.querySelectorAll('[data-slot="tooltip-content"]')]
  const root = nodes[nodes.length - 1]
  if (!root) return []
  return [...root.querySelectorAll<HTMLElement>(':scope > div > div')]
    .filter(r => r.style.display !== 'none')
    .map((r) => {
      // 行 = 「标签轨 + 值轨」两段(**直属**子 span)。LUMEN D8 起行本体是 KvRow,
      // 值轨内层还会包一枚值 span ⇒ 只取直属子,否则同值被数两遍。
      const parts = [...r.querySelectorAll(':scope > span')].map(s => (s.textContent ?? '').trim())
      return parts.join('|')
    })
}

afterEach(() => {
  for (const w of wrappers) w.unmount()
  wrappers = []
})

/**
 * 单元格**双行容器**(**末个** `flex-col` 块)两行对齐判据(EUROPIUM_V1 D4
 * + TERBIUM_V1 D1 适配:LatencyCell 双段竖线也是 flex-col,取末个 = 文本双行容器)。
 * 只判格内自身结构 —— 浮层正文里的 `KvRow` 仍走右贴(键左值右,另一条通则),
 * 不属本判域。
 *
 * **LUTETIUM_V2 D7(业主第六十九次令⑪,2026-10-15)改判**:两行回到**起始对齐**
 * —— 列档(`COL.metric`)已摘水平居中令牌(令⑪「横向左对齐」),格内自管的
 * 主轴必须同批同向,否则「td 左贴、格内仍居中」= 两处不同源。
 * 判源链:EUROPIUM D4 左贴 → YTTERBIUM D8 令⑧ 居中 → **本令⑪ 回左贴**;
 * 纵向仍是取中(基线不写方向 = 竖向重心,令⑪ 的「重力」= 纵向 middle)。
 */
function assertDoubleLineStartAligned(wrapper: VueWrapper): void {
  const cols = wrapper.findAll('span').filter(s => s.classes().includes('flex-col'))
  const col = cols[cols.length - 1]
  expect(col, '双行容器(flex-col)在位').toBeTruthy()
  expect(col!.classes(), '容器纵向轴取中(令⑪ 的「重力」= 纵向)').toContain('items-center')
  const rows = [...(col!.element as HTMLElement).children] as HTMLElement[]
  expect(rows.length, '恒双行').toBe(2)
  for (const r of rows) {
    expect(r.className, '行主轴左贴(令⑪ 横向左对齐)').toContain('justify-start')
  }
}

describe('TokenUsageCell(要求②:四指标同名同值)', () => {
  /** 单源形状:折线吃 TokenPoint,单元格 props 是它的四列入参投影 */
  const tp = {
    total_tokens: 12_345,
    prompt_tokens: 9_000,
    completion_tokens: 3_345,
    cached_tokens: 2_000,
  }
  const point = {
    total: tp.total_tokens,
    prompt: tp.prompt_tokens,
    completion: tp.completion_tokens,
    cached: tp.cached_tokens,
  }

  // RUBIDIUM_V1 D4/V362(第五十一次业主后令⑤)改写:格内**双行** = 行 1 输入+输出、
  // 行 2 缓存(>0 才显);旧「单值」契约随双行制退役。
  // TERBIUM_V1 D1(第六十三次业主令①「Token 的输入是不包含缓存的」):行 1 输入值
  // = `prompt − cached`(uncached;与折线/浮层 `uncached_input` 同值)。
  it('格内双行恒显:行 1 = 输入+输出,行 2 = 缓存', async () => {
    const wrapper = await mountAt(TokenUsageCell, point)
    const text = wrapper.text()
    expect(text).toContain(t('usageKpi.seriesUncachedInput'))
    // 输入 = 未命中缓存的输入(prompt − cached),非全量 prompt
    expect(text).toContain(formatQty(point.prompt - point.cached))
    expect(text).not.toContain(formatQty(point.prompt))
    expect(text).toContain(t('usageKpi.seriesOutput'))
    expect(text).toContain(formatQty(point.completion))
    expect(text, '缓存行应出现(cached > 0)').toContain(t('usageKpi.seriesCached'))
    expect(text).toContain(formatQty(point.cached))
  })

  // EUROPIUM_V1 D3(第六十一次业主令②「必须双行显示数据」):旧契约「缓存为 0 ⇒
  // 第二行不渲染」被**反转** —— 缺值不塌行,零值照显。
  it('缓存为 0 ⇒ 第二行仍渲染(恒双行)', async () => {
    const wrapper = await mountAt(TokenUsageCell, { ...point, cached: 0 })
    const text = wrapper.text()
    expect(text, '缓存行恒在').toContain(t('usageKpi.seriesCached'))
    expect(text, '零值照显').toContain(formatQty(0))
  })

  // EUROPIUM_V1 D4(令⑤)立「左对齐」→ YTTERBIUM_V1 D8(令⑧)居中 →
  // **LUTETIUM_V2 D7(令⑪)回归左贴**:度量三格同批同向(浮层 KvRow 仍键左值右)。
  it('两行值左贴(TokenUsageCell 令⑪)', async () => {
    const wrapper = await mountAt(TokenUsageCell, point)
    assertDoubleLineStartAligned(wrapper)
  })

  it('展开行集 = TOKEN_SERIES 全集,标签与折线逐字同源', async () => {
    await mountAt(TokenUsageCell, point)
    const rows = tipRows()
    expect(rows.length, '行数必须与折线线集同集').toBe(TOKEN_SERIES.length)
    TOKEN_SERIES.forEach((s, i) => {
      expect(rows[i], `第 ${i} 行`).toBe(`${t(s.label)}|${formatNumber(s.value(tp))}`)
    })
  })

  it('未缓存输入按「prompt − cached」派生,与折线同式(非第二个数)', async () => {
    await mountAt(TokenUsageCell, point)
    const uncached = TOKEN_SERIES.find(s => s.key === 'uncached_input')
    expect(uncached, '四指标集必须含未缓存输入位').toBeTruthy()
    const row = tipRows().find(r => r.startsWith(t(uncached!.label)))
    expect(row).toBe(`${t(uncached!.label)}|${formatNumber(point.prompt - point.cached)}`)
  })

  it('零值不得从提示里消失(HZ-08 反转后仍成立)', async () => {
    await mountAt(TokenUsageCell, { ...point, completion: 0, cached: 0 })
    const rows = tipRows()
    expect(rows.length).toBe(TOKEN_SERIES.length)
    expect(rows).toContain(`${t('usageKpi.seriesOutput')}|0`)
  })
})

describe('LatencyCell(要求⑩三名三值;TERBIUM D1 双段竖线制)', () => {
  // CERIUM_V1 D2(业主令②「竖线太丑且错位和文本重叠」)改写:前置 3px 竖杆退役,
  // 改为行 1 前置**色点**;TERBIUM_V1 D1(第六十三次业主令⑤「首字要标注『首字』,
  // 且首字和耗时前面都需要有竖线颜色指示,上半段 = 首字的颜色、下半段 = 耗时的
  // 颜色,颜色标准不同」)再改判:色点退役,前置**双段竖线**(上段 ttft 色档 /
  // 下段 duration 色档,各自独立定档)+ 行 1 前置「首字」文字标签。
  // 格内双行与三名三值(V21)契约不变。
  it('格内双行:行 1 = 首字(标签在位),行 2 = 耗时;双段竖线在位且无绝对定位', async () => {
    const wrapper = await mountAt(LatencyCell, { latency: 1234, ttft: 320, duration: 1500 })
    const text = wrapper.text()
    // 行 1 = 「首字」文字标签 + 首字值(令⑤);行 2 = 耗时(标签在位)
    expect(text).toContain(t('billing.columnTtft'))
    expect(text).toContain(formatLatency(320))
    expect(text).toContain(t('metrics.duration'))
    expect(text).toContain(formatLatency(1500))
    // 上游段不进格(浮层承载)
    expect(text).not.toContain(formatLatency(1234))
    // 双段竖线 = 流内 flex-col 圆角杆(旧绝对定位竖杆禁回潮):两段色块(上段首字色/下段耗时色)
    const bar = wrapper.find('span[aria-hidden="true"].rounded-full')
    expect(bar.exists(), '双段竖线元素在位').toBe(true)
    const segments = bar.findAll(':scope > span')
    expect(segments.length, '两段 = 首字段 + 耗时段').toBe(2)
    expect(wrapper.html()).not.toContain('absolute')
  })

  it('展开三行 = 延迟 + 首字 + 耗时,每行仅两段且三名互异(零旁白子句)', async () => {
    await mountAt(LatencyCell, { latency: 1234, ttft: 320, duration: 1500 })
    const rows = tipRows()
    expect(rows).toEqual([
      `${t('metrics.latency')}|1234 ms`,
      `${t('billing.columnTtft')}|320 ms`,
      `${t('metrics.duration')}|1500 ms`,
    ])
    // 三名必须是三个词:任一标签复读 = 「同一枚数被叫两个名字」回潮(V21)
    expect(new Set(rows.map(r => r.split('|')[0])).size, '三行标签必须互异').toBe(3)
  })

  it('该表无首 Token 维度时只剩两行(不得显示为 0)', async () => {
    await mountAt(LatencyCell, { latency: 1234, duration: 1500 })
    expect(tipRows()).toEqual([
      `${t('metrics.latency')}|1234 ms`,
      `${t('metrics.duration')}|1500 ms`,
    ])
  })

  // EUROPIUM_V1 D3(令②):耗时行**恒显**(null 走占位破折号)—— 旧契约「null 行不渲染」反转。
  it('未采集 → 双行皆破折号(恒双行),明细不伪装成毫秒数', async () => {
    const wrapper = await mountAt(LatencyCell, { latency: null, ttft: null, duration: null })
    const text = wrapper.text()
    expect(text).toContain(formatLatency(null))
    expect((text.match(/—/g) ?? []).length, '两行各一枚破折号').toBe(2)
    expect(text, '耗时行恒在(占位)').toContain(t('metrics.duration'))
    const rows = tipRows()
    expect(rows.length).toBe(3)
    expect(rows.join('|')).not.toMatch(/\b0 ms\b/)
    expect(rows[1]).toBe(`${t('billing.columnTtft')}|—`)
  })

  it('两行值左贴(LatencyCell 令⑪:与列档缺省同向)', async () => {
    const wrapper = await mountAt(LatencyCell, { latency: 1234, ttft: 320, duration: 1500 })
    assertDoubleLineStartAligned(wrapper)
  })
})

// IODINE_V1 D3(第八十三次业主令②):金额对 = 消费(应付/实付)与生产(应收/实收)
// 两种 mode;两行恒显,浮层同两行。
// BERKELIUM D3(令②)分域改判:cell 档 = 表格格内左贴(R6,缺省);kv 档 = 详情弹层
// KvRow 键左值右(V28/V33)—— 左贴判据收窄到 cell 档,kv 档另立用例。
describe('AmountPair(分域双档 + 恒双行 + 生产标签)', () => {
  for (const mode of ['consumer', 'producer'] as const) {
    const primary = mode === 'consumer' ? 'billing.payable' : 'billing.receivable'
    const secondary = mode === 'consumer' ? 'billing.charged' : 'billing.received'
    it(`${mode}:cell 档双行恒显左贴(${primary} / ${secondary})`, async () => {
      const wrapper = await mountAt(AmountPair, { mode, primary: 1.2345, secondary: 1.2345 })
      const text = wrapper.text()
      expect(text).toContain(t(primary))
      expect(text).toContain(t(secondary))
      expect(text).toContain(formatUsd(1.2345))
      const block = wrapper.find('span.block.tabular-nums')
      expect(block.exists(), '双行块在位').toBe(true)
      const rows = [...(block.element as HTMLElement).children] as HTMLElement[]
      expect(rows.length, '恒双行').toBe(2)
      for (const r of rows) {
        expect(r.className, '行主轴左贴(令⑪;cell 档)').toContain('justify-start')
      }
    })

    it(`${mode}:kv 档 = 原价、实际资金两条 KvRow(WO-118 令⑨ 两数呈现)`, async () => {
      const wrapper = await mountAt(AmountPair, { mode, layout: 'kv', primary: 1.2345, secondary: 1.2345 })
      const rows = wrapper.findAll('[data-slot="kv-row"]')
      expect(rows.length, '应付/实付(应收/实收)两数').toBe(2)
      for (const r of rows) {
        expect(r.find('.kv-label').exists(), '键轨在位').toBe(true)
        expect(r.find('.kv-value').classes(), '值轨右贴(V28)').toContain('justify-end')
      }
      expect(wrapper.text()).toContain(formatUsd(1.2345))
    })

    it(`${mode}:浮层披露原价、实际资金两行(折后第三概念呈现退役)`, async () => {
      await mountAt(AmountPair, { mode, primary: 1, secondary: 0.5 })
      expect(tipRows()).toEqual([
        `${t(primary)} (${t('billing.originalPrice')})|${formatUsd(1)}`,
        `${t(secondary)}|${formatUsd(0.5)}`,
      ])
    })
  }

})
