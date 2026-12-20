import { expect, test } from '@playwright/test'
import { appRoutes, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * IRIDIUM_V1 D6/D8(业主要求⑥⑧)的真机几何判据。
 *
 * 两条都是**量结果**,不是量符号:
 *  · [xv] 弹层正文零墨溢出(要求⑥「文本过长要省略或换行,而不是整个对话框可以横向滑动」)
 *    —— 逐条路由试开可达弹层,量模态正文根的 `scrollWidth vs clientWidth`。
 *    为什么必须在真机:jsdom 无布局引擎,单测只能钉 class 接线(`modal-overflow.spec.ts`),
 *    「溢出到底存不存在」只有浏览器能回答。
 *  · [xvi] 卡头控件不被拉长(要求⑧「新建平台的按钮被无限拉长」)
 *    —— 克隆同一节点到 `width:max-content` 量其**固有宽**,再与实宽比。
 *    直接量「被拉长」这件事本身,而不是「有没有写某个 class」的代理指标
 *    (V37/CHROMA 的教训:代理判据会放行真缺陷)。
 *
 * m01 覆盖的是**页面**零横滑;它从不点开弹层,故这两臂独立成条。
 *
 * 本用例自己的教训(两轮假绿):判据一度按 `[data-slot="dialog-trigger"]` 选触发器,
 * 而本站多数弹层由 `open` ref 驱动(普通 `Button` + `@click`)⇒ 一个都选不中,
 * `dialogsChecked` 恒 0 却「全绿」。自证下限就是把这类空转变红的唯一手段。
 */
const VIEWPORTS = [375, 1280] as const
/** 每条路由最多试开多少枚候选(候选 ≠ 弹层:点了不出弹层的钮也占额)。 */
const MAX_CANDIDATES_PER_ROUTE = 8
/** 每条路由最多量几个弹层(控住全矩阵时长)。 */
const MAX_DIALOGS_PER_ROUTE = 2
/** 注入探针文本(300 个不间断字符):任何不能收缩的内容都会把它撑出墨溢出。 */
const LONG_TEXT = 'x'.repeat(300)

/**
 * 候选面 = 主区**所有可见按钮** ∪ 三种显式模态触发器,再减两类。
 *
 * 为什么广到「所有按钮」:见上(按属性/按 testid 命名挑都会静默退化;
 * UsersPage 一类页面的开门钮根本不带 testid)。
 * 「到底出没出弹层」由 `DIALOG_SEL` 判定,不由选择器猜。
 *
 * 两类排除是**前提**而非优化(全矩阵共用一个种子库且用例并行):
 *  · `role="switch"` = 行内启停,点击即写库;
 *  · 执行类动词 = 保存/提交/删除/确认…(开面类动词「创建/新增/查看」不在此列,
 *    它们正是本题要量的弹层入口;执行钮的确认路径一律 useConfirm,但探针无需冒险)。
 */
const CANDIDATE_SEL = [
  'main button:visible',
  '[data-slot="dialog-trigger"]:visible',
  '[data-slot="alert-dialog-trigger"]:visible',
  '[data-slot="sheet-trigger"]:visible',
].join(', ')
const EXEC_WORDS = ['保存', '提交', '删除', '确认', '确定', '恢复', '重建', '备份', '兑换', '订阅', '发送', '解绑', '登出', '退出']
/**
 * 已登记的**压力档残留**(要求⑥):灌 300 个不间断字符后仍能把正文根撑宽的路由。
 *
 * 自然态(业主所见形态)零残留 ⇒ 要求⑥本身已闭合;这条登记的是「无空格超长 token」
 * 这一极端形状的余量:根因是 min-content 沿 `CardDescription`/flex 链上冒,
 * 修法 = 逐点 `min-w-0`(V28 既有纪律),不是再往基元上加一刀(加 `[&_*]:min-w-0`
 * 会压掉表内刻意登记的 `min-w-*` 档宽地板,实测判据反而失真)。
 * 两侧都管:新出现的路由 = 红;登记却不再命中的路由 = 红(门禁随载体改名,禁留死行)。
 */
const KNOWN_STRESS_ROUTES: Record<number, string[]> = {
  // 两档视口同集(实测):撑宽点都落在「Card/CardContent 的 flex 链缺 min-w-0」这一类上。
  // 键为归一后的路由(数字 id → `:id`),登记与实测两侧都必须逐条对上。
  // PALLADIUM D9′:`/console/providers/:id/models` 与 `/console/redeem-codes` **删行** ——
// 两页的撑宽点同为「弹层说明段遇不可断长串」,`assets/index.css` 给说明类槽位补
// `overflow-wrap: anywhere`(修在本站样式,基元层零差)后一并归零;同一次修复也让
// `/console/settings/api` 的撑宽点消失(它此前不在登记面,故无需加行亦无需删行)。
// CAESIUM D4:`/console/plans` **删行** —— 该页的撑宽点是计划表单弹层(24 字段 +
  // 两组 repeater),表单升格为独立页后弹层物理消失,残留随之归零。登记面的规则是
  // 「修好了就得删行(禁死行冒充覆盖)」,本行即该规则的一次真实执行记录。
  // FERRUM_V1 D5/D11:计划域整体物理退役(`/console/plans` 路由只余书签 redirect)——
  // 该页及其弹层已不存在,本登记面照旧零行(禁再添死行)。
  // RUTHENIUM_V1 D4:弹层内 FieldDescription(裸 <p>)纳入 anywhere 闸
  // (index.css,修类不修点)⇒ 本登记面此前五条全部治愈,按「修好了就得删行」
  // 规则清空;删除线登记:mail?tab=assets / oauth / platform-models/:id /
  // settings/mail / users(375 与 1280 两档同批)。
  375: [],
  1280: [],
}
/** 三种模态载体都算「弹层」(Dialog / AlertDialog / Sheet)。 */
const DIALOG_SEL = [
  '[data-slot="dialog-content"]',
  '[data-slot="alert-dialog-content"]',
  '[data-slot="sheet-content"]',
].join(', ')

type HeaderProbe = { checked: number, stretched: string[] }
/** 一枚弹层的测量:自然态墨溢出 + 逐叶灌长值后的首因清单。 */
type DialogGeo = { name: string, natural: { scroll: number, client: number }, injected: number, offenders: string[] }

test.describe('IRIDIUM 弹层横滑与卡头控件真机判据', () => {
  for (const width of VIEWPORTS) {
    test(`弹层零墨溢出 + 卡头控件固有宽 @${width}`, async ({ page }) => {
      // 全路由 × 候选试开 = 天然长用例(缺省 45s 不够;复位后实测 ~40s)
      test.setTimeout(900_000)
      await page.setViewportSize({ width, height: 900 })
      await loginAs(page, env.users.admin, env.users.adminPassword, '/console/models/platform')

      const measured: DialogGeo[] = []
      let headerChecked = 0
      const problems: string[] = []
      const known = KNOWN_STRESS_ROUTES[width] ?? []
      const stressSeen = new Set<string>()

      for (const route of appRoutes()) {
        // 先导航再量:否则量到的是**上一条路由**的 DOM(本用例首轮即以此暴露了自己的缺陷)
        await gotoApp(page, route)
        // ── [xvi] 卡头控件:实宽 > 固有宽 + 1px 即为被拉长 ──────────────────
        const probe = await page.evaluate<HeaderProbe>(() => {
          const out: HeaderProbe = { checked: 0, stretched: [] }
          // 选择器排除 Select 触发器:它自带**显式宽度**(如筛选器 `w-44`),那是
          // V36/V37 要求的地板而非「被容器拉长」;本判据只管动作按钮。
          for (const el of Array.from(document.querySelectorAll('[data-slot="card-header"] button:not([data-slot="select-trigger"])'))) {
            if (!(el instanceof HTMLElement) || el.closest('[data-slot="card-header"] [data-slot="card-header"]')) continue
            const cs = getComputedStyle(el)
            const real = el.getBoundingClientRect().width
            if (real <= 0) continue
            // 两类刻意豁免(都不是「被容器拉长」):
            //  ① **有界档**才可豁免(PLUMBUM_V1 D6 / 审计 PB-28 改判):旧形态按
            //     「自带 `w-full`」直通放行 —— 而被判缺陷的正是**错误地**声明了
            //     `w-full` 的那一件(DateRangePicker 触发器);且豁免理由引用的
            //     `w-full sm:w-auto` 已被 `07a5f56` 删除 = 理由失真。现判据 =
            //     「声明了满宽 **且** 有上界(`max-width` 非 none)」才豁免。
            //  ② 脱离文档流(`absolute`/`fixed`)= 克隆测量本身无效:它的框由**包含块**
            //     的 `inset` 决定,摘到 body 下换了包含块 ⇒ 「固有宽」是测量伪影
            //     (清除钮 `absolute inset-y-0 right-1`,实宽 24 vs 伪影 16)。
            //  FULLVALIDATION_V1 D6 修正:上界可能声明在**包裹层**而非触发器自身 ——
            //  DateRangePicker 形态即如此(`DatePicker.vue` 包裹层 `relative w-full
            //  max-sm:max-w-64`,触发器本体仅 `w-full`)⇒ 旧形只查自身 `maxWidth`
            //  判 `none` 而漏豁免,把「刻意的窄档满宽 + 256 上界」误报成被拉长。
            //  本修正逐级上溯(≤3 层)找**声明了 `w-full` 的祖先**取其 max-width,
            //  规则语义不变(仍是「满宽 **且** 有上界才豁免」)。
            const bounded = (() => {
              if (cs.maxWidth !== 'none' && cs.maxWidth !== '') return true
              let p: HTMLElement | null = el.parentElement
              for (let i = 0; i < 3 && p; i++, p = p.parentElement) {
                const pcs = getComputedStyle(p)
                if (/\bw-full\b/.test(p.className) && pcs.maxWidth !== 'none' && pcs.maxWidth !== '') return true
              }
              return false
            })()
            //  ③ RADIUM_V1 D12：**方形图标控件**(32×32 圆钮 / `icon-*` 档)不属「被拉长」——
            //     它的宽高由自身尺寸档决定(max-content 克隆量到的是图标墨宽)，容器不参与。
            //     判据仍是量结果：宽高相等且 ≤40px ⇒ 拉伸在几何上不可能发生。
            const height = el.getBoundingClientRect().height
            if ((/\bw-full\b/.test(el.className) && bounded)
              || (cs.position !== 'static' && cs.position !== 'relative')
              || (Math.abs(real - height) <= 1 && real <= 40)) continue
            const ghost = el.cloneNode(true) as HTMLElement
            ghost.style.cssText = 'position:absolute;left:-9999px;top:0;width:max-content;max-width:none;flex:0 0 auto'
            document.body.append(ghost)
            const natural = ghost.getBoundingClientRect().width
            ghost.remove()
            out.checked += 1
            if (natural > 0 && real > natural + 1) {
              out.stretched.push(`${(el.textContent ?? el.getAttribute('aria-label') ?? '?').trim().slice(0, 24)} 实宽 ${real.toFixed(0)} > 固有 ${natural.toFixed(0)}`)
            }
          }
          return out
        })
        headerChecked += probe.checked
        for (const s of probe.stretched) problems.push(`[xvi] ${route} @${width}: ${s}`)

        // ── [xv] 试开弹层并量墨溢出 ──────────────────────────────────────
        // 候选按稳定签名(role/slot/testid/aria/text × 同名序)逐一重定位:异步卡或
        // DOM 增删会让索引移位(曾把别的钮错点成后插入的协议开关);过滤在 Node 侧做。
        const readCands = () => page.locator(CANDIDATE_SEL).evaluateAll(els => els.map((el, i) => ({
          i,
          role: el.getAttribute('role'),
          slot: el.getAttribute('data-slot'),
          testid: el.getAttribute('data-testid'),
          aria: el.getAttribute('aria-label'),
          text: (el.textContent ?? '').trim(),
        })))
        const sigOf = (c: { role: string | null, slot: string | null, testid: string | null, aria: string | null, text: string }) =>
          JSON.stringify([c.role, c.slot, c.testid, c.aria, c.text])
        const initial = await readCands()
        const occOf = new Map<string, number>()
        const cands = initial.map(c => {
          const key = sigOf(c)
          const occ = occOf.get(key) ?? 0
          occOf.set(key, occ + 1)
          return { ...c, key, occ }
        })
        // 排除四类:启停写库件 / 组合框与菜单(出的是 listbox、menu,不是模态)/ 执行类动词。
        const NON_DIALOG_SLOTS = ['dropdown-menu-trigger', 'select-trigger', 'combobox-trigger']
        const targets = cands
          .filter(c => c.role !== 'switch' && c.role !== 'combobox')
          .filter(c => !(c.slot && NON_DIALOG_SLOTS.includes(c.slot)))
          .filter(c => !EXEC_WORDS.some(w => c.text.includes(w)))
          .slice(0, MAX_CANDIDATES_PER_ROUTE)
          .map(c => ({ key: c.key, occ: c.occ }))
        let openedHere = 0
        for (const target of targets) {
          // 只在页面真的变了时才重新导航(点了行级钮跳走 / 有残留模态)。
          // 逐候选 `gotoApp` = 34 路由 × ≤10 候选的整页加载,单测直接吃满 45s 超时(实踩)。
          if (new URL(page.url()).pathname !== route
            || await page.locator(DIALOG_SEL).first().isVisible().catch(() => false)) {
            await gotoApp(page, route)
          }
          // 按稳定签名重新定位:索引快照会因异步卡/DOM 增删移位(曾把别的钮错点成后插入的协议开关)。
          const fresh = await readCands()
          const seen = new Map<string, number>()
          let i = -1
          for (const c of fresh) {
            const key = sigOf(c)
            const occ = seen.get(key) ?? 0
            seen.set(key, occ + 1)
            if (key === target.key && occ === target.occ) { i = c.i; break }
          }
          if (i < 0) continue
          const trigger = page.locator(CANDIDATE_SEL).nth(i)
          try {
            // `dispatchEvent` 而非 `click()`:真点击要等可操作态(滚动/稳定/未被遮挡),
            // 移动端档大量「在折叠区里但可见」的候选会把每条路由拖满超时(实测 180s 不够)。
            // 本站开面钮一律 `@click`,合成事件即足以驱动;判据仍由「模态是否出现」说话。
            await trigger.dispatchEvent('click')
          }
          catch {
            continue // 已脱离 DOM ⇒ 该枚不可达,不计入判据
          }
          const dialog = page.locator(DIALOG_SEL).first()
          if (!await dialog.isVisible().catch(() => false)) {
            await page.keyboard.press('Escape')
            continue
          }
          // 等弹层自身取数完成(reveal/预检/绑定名单都是开框后发的请求):量早了
          // 值叶子还不存在 ⇒ 注入数归零 ⇒ 压力档双向登记(`seen == known`)会假漂移。
          // 判据用「有一枚可灌的值叶」而不是固定 sleep(实测 200ms 三轮稳定,但
          // 全矩阵并行时是这条登记最容易先炸的地方 —— 症状 = 某路由从 seen 里消失)。
          await expect(dialog.locator('.kv-value, p, dd, span').first()).toBeVisible({ timeout: 3000 })
            .catch(() => undefined)
          const geo = await dialog.evaluate((el, longText) => {
            const box = (node: Element) => {
              const c = node as HTMLElement
              return { scroll: c.scrollWidth, client: c.clientWidth }
            }
            // 正文根 = 模态壳内真正承载内容的那层(overflow-y 宿主);量壳与量正文同判。
            const natural = box(el)
            // 灌入超长不间断文本:**逐叶**灌、逐叶量、灌完还原 —— 一次全灌再量的话
            // 宽度是各叶叠加的结果,报出来的 scrollWidth 指不到「哪一枚不能收缩」
            // (实测同一串号在三种豁免口径下纹丝不动,即因于此)。
            // 只碰**承载数据的值叶子**:键名/表头/字段标签是作者写的短词条
            // (V28 键名轨按设计永不收缩),灌 300 字符不构成业主会遇到的形态;
            // 表内同理排除(auto 表格布局按内容求最小宽,`min-w-0` 对表格轨道无效,
            // 那是「表格是否 `table-fixed`」的另一道题,已实测登记 §7 余量)。
            const offenders: string[] = []
            let injected = 0
            for (const node of Array.from(el.querySelectorAll<HTMLElement>('.kv-value, p, dd, span, code'))) {
              if (injected >= 24 || offenders.length >= 3) break
              if (node.children.length > 0) continue
              if (node.closest('.kv-label, th, label, h3, h4, table')) continue
              const original = node.textContent ?? ''
              if (!original.trim()) continue
              injected += 1
              node.textContent = longText
              const grown = box(el)
              if (grown.scroll > grown.client + 1) {
                offenders.push(`<${node.tagName.toLowerCase()} class="${(node.className ?? '').slice(0, 40)}"> → ${grown.scroll}/${grown.client}`)
              }
              node.textContent = original
            }
            return { natural, injected, offenders }
          }, LONG_TEXT)
          measured.push({ name: `${route}#${i}`, ...geo })
          if (geo.natural.scroll > geo.natural.client + 1) {
            problems.push(`[xv] ${route}#${i} @${width}: 自然态墨溢出 scrollW ${geo.natural.scroll} > clientW ${geo.natural.client}`)
          }
          if (geo.offenders.length > 0) {
            // 归一路径段:种子自增 id 会随批漂移(`/console/models/platform/2` ↔ `/console/models/platform/3`),
            // 登记面按 `:id` 记忆,否则每轮要换一批行。
            const key = route.replace(/\/\d+(?=\/|$)/g, '/:id')
            stressSeen.add(key)
            if (!known.includes(key)) {
              problems.push(`[xv-stress] ${route}#${i} @${width}: 新增长值不可收缩(量 ${geo.injected} 枚值叶,首因 ${geo.offenders.join(' ; ')})`)
            }
          }
          await page.keyboard.press('Escape')
          if (++openedHere >= MAX_DIALOGS_PER_ROUTE) break
        }
      }

      const uniq = [...new Set(problems)]
      // 覆盖率随失败信息一起给出:pass 时不打印(仓库 eslint 禁 console.log),
      // fail 时 Playwright 会把明细连同 diff 一起吐出来。
      const seen = [...stressSeen].sort()
      expect(uniq, `弹层墨溢出 / 卡头控件拉长清单(共量 ${measured.length} 个弹层;压力档实测撑宽 = ${seen.join(' ')})`).toEqual([])
      // 扫描面自证(命中过少 = 本用例空转)
      expect(measured.length, `必须真的打开并量过弹层(@${width})`).toBeGreaterThanOrEqual(6)
      expect(headerChecked, `必须真的量过卡头控件(@${width})`).toBeGreaterThanOrEqual(3)
      // 登记面自证:残留必须逐条**仍然**成立 —— 修好了就得删行(禁死行冒充覆盖)
      expect(seen, `压力档残留登记已漂移(@${width})`).toEqual([...known].sort())
    })
  }
})
