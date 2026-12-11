import { expect, test, type Page } from '@playwright/test'
import { appRoutes, gotoApp } from '../fixtures/helpers'

/**
 * OBSIDIAN_V2 D6/D11(业主要求⑧):同屏重复文本探针。
 *
 * 判据 = **业主可见结果**:同一屏上同一非空文案同时出现 ≥2 次即违规
 * (不是「字符串在仓库里出现几次」—— 跨屏复用同一键是正确做法)。
 *
 * 扫描面刻意限定为**页面骨架**(页题 / 卡题 / 卡述 / 弹层题述 / 分区名):
 * 表体与列表行的逐行同串是表格的天然形态,计入 = 假阳性机器,
 * 而业主点名的两处(页题双现 DP-02、配额串双现 DP-01)全部落在骨架面。
 */

/**
 * 扫描面 = 「页头 / 卡头 / 弹层头 / 分区名」四处骨架,**且限定在内容区 `main` 之内**。
 * 侧栏/顶栏属常驻导航:导航项文字与当前页标题同名(「系统设置」)是定位手段,
 * 不是业主要求⑧所指的信息重复。
 * 同样**不含** `[data-slot="field-label"]` 与 `[data-slot="empty-*"]`:
 * 前者在 repeater 里逐行同名(「周期」「价格」×4 = 天然形态),
 * 后者跨卡同名(两张空卡都写「暂无数据」= 正确呈现),计入只会量产假阳性。
 */
const CHROME_SELECTOR = [
  'main h1',
  'main h2',
  'main h3',
  'main [data-slot="card-title"]',
  'main [data-slot="card-description"]',
  'main [data-slot="dialog-title"]',
  'main [data-slot="dialog-description"]',
  'main [role="tab"]',
].join(', ')

/**
 * 天然重复串(纯数字/时间/标点/单符号)不计违规。
 * FERRUM_V1 D12(判据现代化):**带币种前缀的金额**(`$0.00` / `$0.009600`)同属「纯值」——
 * KPI 卡把值放 `card-title`(StatCards 形态),两枚 KPI 数值等值是**数据巧合**而非文案重复
 * (账单「消费合计/生产合计」同落零、平台账户 revenue/cost/margin 同值实测)。
 * 业主点名处(页题双现 / 配额串双现)全在**非数值串**面,由本件末条 DP-01 专测独立把守,
 * 故本条不弱化任何在册判据(阈值零放宽,只补币种形态)。
 */
const INHERENT_SOURCE = String.raw`^[$€¥£]?[\d\s.,:%/+\-|·\u2014\u2013]*$`

/**
 * 白名单:同串二次出现属结构必需,每条必须写理由;空表 = 当前零豁免。
 * (登记制而非阈值:新增重复必须显式写理由,否则门禁红。)
 */
const ALLOW_DUPES: Array<{ route: string, text: string, reason: string }> = [
  {
    route: '/console/settings/legal',
    text: '页脚与法务',
    reason: '分区 Tab 名（导航）与该分区 SettingsGroup 标题同文：前者定位、后者分组，均为结构必需（要求⑧登记制）',
  },
]

interface DupHit { text: string, count: number }

async function collectDupes(page: Page): Promise<DupHit[]> {
  const groups = await page.evaluate(([selector, inherent]: [string, string]) => {
    const natural = new RegExp(inherent)
    const norm = (s: string) => s.replace(/\s+/g, ' ').trim()
    const out: Record<string, number> = {}
    for (const el of [...document.querySelectorAll(selector)] as HTMLElement[]) {
      // 只统计自身可见的骨架节点;隐藏(未激活分区/未开弹层)不参与同屏
      if (el.offsetParent === null && el.getClientRects().length === 0) continue
      const text = norm(el.textContent ?? '')
      if (text.length < 2) continue
      if (natural.test(text)) continue
      out[text] = (out[text] ?? 0) + 1
    }
    return Object.entries(out).map(([text, count]) => ({ text, count }))
  }, [CHROME_SELECTOR, INHERENT_SOURCE] as const)
  return groups.filter(g => g.count > 1)
}

for (const route of appRoutes()) {
  test(`同屏零重复文本:${route}`, async ({ page }) => {
    test.setTimeout(60_000)
    await gotoApp(page, route)
    await page.waitForLoadState('load')
    await page.waitForTimeout(400)
    const dupes = await collectDupes(page)
    const allowed = ALLOW_DUPES.filter(a => a.route === route).map(a => a.text)
    const violations = dupes
      .filter(d => !allowed.includes(d.text))
      .map(d => `"${d.text}" ×${d.count}`)
    expect(
      violations,
      `${route} 骨架面重复文案(要求⑧;白名单需写理由):\n  ${violations.join('\n  ')}`,
    ).toEqual([])
  })
}

test('需求点名处:/keys 配额串同屏只出现一次(DP-01)', async ({ page }) => {
  test.setTimeout(60_000)
  await gotoApp(page, '/keys')
  await page.waitForLoadState('load')
  await page.waitForTimeout(400)
  const hits = await page.evaluate(() => {
    const norm = (s: string) => s.replace(/\s+/g, ' ').trim()
    const re = /\d+\s*\/\s*\d+/
    const leaf = (el: HTMLElement) => el.children.length === 0
    return [...document.querySelectorAll('body *')]
      .filter(el => leaf(el) && re.test(norm(el.textContent ?? '')))
      .map(el => norm(el.textContent ?? ''))
  })
  // 表体里的 Token/费用数字不参与(它们不含「x/y」配额形态);骨架面旧形态为 2 处
  expect(hits.length, `/keys 配额串出现 ${hits.length} 次:${hits.join(' | ')}`).toBeLessThanOrEqual(1)
})

test('重复文本白名单不腐化(每条必须指向在册路由且写明理由)', () => {
  const all = appRoutes()
  for (const a of ALLOW_DUPES) {
    expect(all, `白名单路由 ${a.route} 已不在册`).toContain(a.route)
    expect(a.reason.length, `${a.route} 的豁免理由不得短于 8 字`).toBeGreaterThan(7)
  }
})
