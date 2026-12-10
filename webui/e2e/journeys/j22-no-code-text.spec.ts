import { expect, test, type Page } from '@playwright/test'
import zh from '../../src/locales/zh'
import ja from '../../src/locales/ja'
import { appRoutes, gotoApp, switchLang } from '../fixtures/helpers'

/**
 * CHROMA_V1 D6(业主要求⑥ · 不变量 V41)—— 界面文本零「代码形状」类级探针。
 *
 * 症状:系统设置页 Appbar 显示 `e=>zS(String(e.section??""))`。词典/编码侧的门禁
 * (`DYNAMIC_KEY_DOMAINS` 只证明拼出的键四语都存在)对它是**结构性空转** ——
 * 缺陷不在键缺失,而在「取键器未解引用就被当译文渲染」。
 *
 * 故本探针判在**业主可见结果**上:任何路由的任何可见元素文本节点不得含码形状串。
 * 类级而非点级:下一个「函数/对象被插值成源码」的同族缺陷当场红。
 */

/** 与 `src/lib/pageTitle.ts::CODE_SHAPE_RE` 同义(闭包看不到模块作用域 ⇒ 以串传入 evaluate)。 */
const CODE_SHAPE_SOURCE = String.raw`=>|\?\?\s*['"]|\bfunction\s*\(|\bString\(`

/**
 * 白名单:合法含码形状的可见文本,每条必须写理由;空表 = 当前零豁免。
 * (登记制而非阈值,同 d01 的 ALLOW_DUPES 范式。)
 */
const ALLOW_CODE_SHAPE: Array<{ route: string, hit: string, reason: string }> = []

interface TextHit { selector: string, text: string }

async function collectCodeShape(page: Page): Promise<TextHit[]> {
  return page.evaluate((source: string) => {
    const re = new RegExp(source)
    const out: TextHit[] = []
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const text = (n.textContent ?? '').trim()
      if (!text || !re.test(text)) continue
      const el = n.parentElement
      if (!el || el.offsetParent === null) continue
      const path: string[] = []
      for (let cur: HTMLElement | null = el; cur && path.length < 3; cur = cur.parentElement) {
        const tag = cur.tagName.toLowerCase()
        const slot = cur.getAttribute('data-slot')
        path.unshift(slot ? `${tag}[data-slot=${slot}]` : tag)
      }
      out.push({ selector: path.join('>'), text: text.slice(0, 120) })
    }
    return out
  }, CODE_SHAPE_SOURCE)
}

for (const route of appRoutes()) {
  test(`界面零代码形状文本:${route}`, async ({ page }) => {
    test.setTimeout(60_000)
    await gotoApp(page, route)
    await page.waitForLoadState('load')
    await page.waitForTimeout(300)
    const hits = await collectCodeShape(page)
    const allowed = ALLOW_CODE_SHAPE.filter(a => a.route === route).map(a => a.hit)
    const offenders = hits.filter(h => !allowed.includes(h.text))
    expect(
      offenders,
      `${route} 渲染出代码形状文本(取键器/对象被插值?): ${offenders.map(o => `${o.selector} «${o.text}»`).join(' | ')}`,
    ).toHaveLength(0)
  })
}

/**
 * 自证(防空转):设置分区 = **同一宿主内的视图切换**（BROMINE_V1 D8 / 令⑨）。
 * 面包屑末位稳定为「系统设置」（单页题），分区 Tab 名互异且选中态随深链走；
 * 若面包屑不渲染或 Tab 条空转，上面的扫描面对设置面即是盲的。
 * 改判留痕(S10/G14):立项时六分区;UNBIHEXIUM D3 mail 分区退役、S06 F10
 * 提供商官网死分区清退后 = 五分区;WO-164 令⑨按领域重组为七分区(非放宽)。
 */
test('自证:设置七分区 = 单页题稳定 + 七个 Tab 名互异 + 选中态随深链', async ({ page }) => {
  const sections = ['site', 'auth', 'api', 'inference', 'billing', 'data', 'legal'] as const
  const labels: string[] = []
  for (const section of sections) {
    await gotoApp(page, `/console/settings/${section}`)
    const crumb = page.getByTestId('breadcrumb-current')
    await expect(crumb).toBeVisible()
    const text = (await crumb.innerText()).trim()
    expect(text.length, `${section} 面包屑末位为空`).toBeGreaterThan(1)
    expect(text).not.toMatch(new RegExp(CODE_SHAPE_SOURCE))
    labels.push(text)
    await expect(
      page.getByRole('tab', { name: zh.consoleSettings.sections[section] }),
      `${section} 深链未选中对应 Tab`,
    ).toHaveAttribute('aria-selected', 'true')
  }
  expect(new Set(labels).size, `七分区必须共用单页题，实得 ${labels.join(' / ')}`).toBe(1)
  // 只数**分区导航条**(首个 tablist);法务卡内的语言/文稿 Tab 是内容件,不是分区。
  const sectionsTablist = page.getByRole('tablist').first()
  const tabs = (await sectionsTablist.getByRole('tab').allTextContents()).map(t => t.trim()).filter(Boolean)
  expect(tabs.length, '七个分区 Tab 必须全部渲染').toBe(7)
  expect(new Set(tabs).size, `七个 Tab 名必须互异，实得 ${tabs.join(' / ')}`).toBe(7)
})

/**
 * STACK_V1 HC-01 · **第二腿(行为面)**:注册表基元的可访问名必须**随语种走**。
 *
 * 结构腿(臂 `HC-01a/b`)只禁掉「`ui/**` 里的静态英文字面」,它测不到另一半:
 * 键写错或词典缺位时 `t()` 会渲染出**键路径串**(`common.toggleSidebar`),
 * 那是拉丁字母、不触 forbid 臂。故本腿把**期望值取自词典本体**(绝不在 e2e 里抄
 * 第二份字符串 —— 抄了就又造出一个事实源),并试两个语种以证明「随动」而非「凑巧」。
 */
test('基元可访问名是词典值且随语种切换(HC-01 第二腿)', async ({ page }) => {
  const dicts = [['zh', zh], ['ja', ja]] as const
  await gotoApp(page, '/console/settings/branding')
  for (const [lang, dict] of dicts) {
    await switchLang(page, lang)
    // 侧栏切换钮:可访问名来自其内嵌 sr-only(HC-01 扩面前的上游英文硬编码位)
    const trigger = page.locator('[data-sidebar="trigger"]')
    await expect(trigger).toBeVisible()
    const name = (await trigger.innerText()).trim()
    expect(name, `${lang} 侧栏切换钮可读名`).toBe(dict.common.toggleSidebar)
    // 面包屑 `<nav>` 的 landmark 名:同一缺陷形态的第二枚基元(证明非点级判据)
    const crumbLabel = await page.locator('[data-slot="breadcrumb"]').first()
      .getAttribute('aria-label')
    expect(crumbLabel, `${lang} 面包屑 landmark 名`).toBe(dict.common.breadcrumb)
  }
})
