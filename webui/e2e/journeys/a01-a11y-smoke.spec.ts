import { AxeBuilder } from '@axe-core/playwright'
import { expect, test, type Page } from '@playwright/test'
import { appRoutes, gotoApp } from '../fixtures/helpers'

/**
 * HORIZON_V1 D12(STK-07)起 · **STACK_V1 A11-05 扩面**:axe 可访问性门禁从 3 条代表
 * 路由抬到**全路由**。
 *
 * 旧形态只扫 3 条路由(站内 55 条 ⇒ 覆盖 5%)⇒ 「表单域实际无门禁」(A11-05 原判)。
 * 现形态:**路由矩阵**与 `m01` / `d01` 共用 `appRoutes()` 单源清单(两份清单必然漂移,
 * 那条教训已登记过),逐条一个 test ⇒ 4 worker 并行且失败即指名路由。
 * 落地当天就抓到 6 枚 critical/serious(无名 combobox × 3、无名只读输入、无名 file 输入、
 * 无名 slider 拇指)⇒ 「门禁面空转」不是修辞。
 *
 * 台账原判的第二腿(开弹层再扫)**本批刻意不装**,理由与替代方案写在本文件末段
 * (本站对话框全走受控 `open`,不存在通用触发件 ⇒ 泛化定位必空转);A11-06 已以
 * 「静态弹层扫描」形态收口(见 `components/app/__tests__/dialog-field-names.spec.ts`)。
 *
 * 阻断级 = `critical` + `serious`(WCAG 2.0 A/AA 里「无法操作 / 无法读出」那一档:
 * 键名、图片替代文本、表单标签、对比度、重复 ID、landmark);`moderate/minor` 打印不阻断。
 * `region`(landmark 分区)仍整体豁免:全站 AppShell 未做 landmark 分区,那是独立工程,
 * 记在册外不许顺手混进本门禁 —— 见下方 `DISABLED_RULES` 的理由栏。
 * 运行对象 = 引导器拉起的真网关 + 生产 dist(禁 dev 核验)。
 */

/** 整体豁免的规则 + 理由(每条必须写,禁空数组式「先关掉再说」)。 */
const DISABLED_RULES: Array<{ id: string; why: string }> = [
  { id: 'region', why: '全站 chrome 未做 landmark 分区(AppShell/SiteHeader 双层容器),属独立工程;开着只会淹没真缺陷' },
]

/** 逐条已审豁免:`(路由, 规则)` 级,必须写理由。新缺陷一律先修再收,不许进这张表。 */
const ALLOW: Array<{ route: string; id: string; why: string }> = []

interface AxeImpact {
  id: string
  impact: string | null
  help: string
  nodes: number
  where: string
  html: string
  summary: string
}

async function scan(page: Page): Promise<AxeImpact[]> {
  let builder = new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
  for (const r of DISABLED_RULES) builder = builder.disableRules([r.id])
  const results = await builder.analyze()
  return results.violations.map(v => ({
    id: v.id,
    impact: v.impact ?? null,
    help: v.help,
    nodes: v.nodes.length,
    where: v.nodes[0]?.target?.join(' ') ?? '?',
    html: (v.nodes[0]?.html ?? '').replace(/\s+/g, ' ').slice(0, 600),
    summary: (v.nodes[0]?.failureSummary ?? '').replace(/\s+/g, ' ').slice(0, 220),
  }))
}

/** 分桶:阻断级(白名单外)/ 记录级。返回的串自带路由与规则,失败信息不必二次定位。 */
function bucket(route: string, violations: AxeImpact[], blocking: string[], noticed: string[]): void {
  for (const v of violations) {
    const exempt = ALLOW.some(a => a.route === route && a.id === v.id)
    const line = `${route} · ${v.id}(${v.impact ?? '?'}, ${v.nodes} 节点)@ ${v.where} <${v.html}> :: ${v.summary}`
    if (exempt) continue
    if (v.impact === 'critical' || v.impact === 'serious') blocking.push(line)
    else noticed.push(line)
  }
}

async function settle(page: Page): Promise<void> {
  await page.waitForLoadState('load')
  // List pages fetch after the shell mounts; scanning before the first data
  // frame sees an empty scroll region (no focusable content). Wait for the
  // network to go quiet, bounded so polling pages cannot stall the matrix.
  await page.waitForLoadState('networkidle', { timeout: 8_000 }).catch(() => {})
  // 图表/表格首帧渲染后几何与可访问性树才稳定(与 m01 同一等待纪律)
  await page.waitForTimeout(400)
}

test.describe('a01-1 axe 全路由矩阵(A11-05)', () => {
  for (const route of appRoutes()) {
    test(`零 critical/serious:${route}`, async ({ page }) => {
      test.setTimeout(90_000)
      const blocking: string[] = []
      const noticed: string[] = []
      await gotoApp(page, route)
      await settle(page)
      bucket(route, await scan(page), blocking, noticed)
      if (noticed.length) console.warn(`[a01] ${route} moderate/minor:\n  ${noticed.join('\n  ')}`)
      expect(blocking, `\n${blocking.join('\n')}`).toEqual([])
    })
  }
})

/**
 * 「开弹层再扫」这条腿**本批刻意不装**,理由是一条实测的架构事实(不是偷懒):
 *
 * 本站对话框/抽屉 **100% 走受控 `open`**(按钮 `@click` 改页面状态 ⇒ `<Dialog :open>`),
 * 全仓 `DialogTrigger` 在 `components/ui/**` 之外**零使用** ⇒ 页面上不存在任何通用触发件
 * 可供泛化定位。实测两种钩子都落空:`data-slot="dialog-trigger"` 在 `as-child` 下被被包件
 * 自己的 `data-slot` 覆盖(本仓第二次撞见,CAESIUM_V1 新证 ⑥ 同型),`aria-haspopup="dialog"`
 * 则根本不出现(reka 只在 `DialogTrigger` 上写它)。
 *
 * 装一条「找不到触发件就 skip」的腿 = 把空转门禁伪装成绿灯(本仓最贵的失效模式)。
 *
 * **A11-06 的收口形态与本注原案不同(改判,见 STACK_V1 §10.50)**:不开 e2e 弹层腿,判据改落
 * `components/app/__tests__/dialog-field-names.spec.ts` 的**静态弹层扫描** —— 实测 24 处开框
 * 赋值全在处理函数里(周围 `<Button` / `<DropdownMenuItem` 命中 0 / 0),泛化点击要先造 24 枚
 * 钩子再写 24 条旅程,覆盖上限仍是那 24 个框;而「控件有没有可访问名」是结构事实,静态一次
 * 吃下 32 段弹层 / 69 枚控件且新写的弹层自动在判据内。**axe-on-open 那半**(对比度 / 焦点
 * 顺序 / 命中区,只有真浏览器测得到)仍留待真出现通用触发面时再补 —— 那才是本腿唯一没被
 * 替代的部分。全路由静态面(本文件 a01-1)已把覆盖从 3 条路由抬到全量,并当场修掉 6 枚 critical/serious。
 */
test('A11-05 白名单不腐化(每条豁免必须指向在册路由且写满理由)', () => {
  const all = appRoutes()
  // 扫描面下限自证:清单缩水(或有人把它换回硬编码三条)时本门禁当场红。
  // 下界取 36 = 实测清单 37 条留 1 条余量(台账原文的「55 条」是**路由记录**数,含
  // redirect/别名/系统设置六分区展开项;门禁吃的是这份可达清单,两者不是一回事)。
  expect(all.length, `axe 路由清单缩水:${all.length}`).toBeGreaterThanOrEqual(36)
  for (const a of ALLOW) {
    expect(all, `豁免项指向不在册路由:${a.route}`).toContain(a.route.split('#')[0])
    expect(a.why.length, `${a.route} · ${a.id} 的豁免未写理由`).toBeGreaterThan(8)
  }
  for (const r of DISABLED_RULES) {
    expect(r.why.length, `整规豁免 ${r.id} 未写理由`).toBeGreaterThan(8)
  }
})
