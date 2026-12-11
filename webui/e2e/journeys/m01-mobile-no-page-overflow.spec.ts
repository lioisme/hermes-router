import { expect, test, type Page } from '@playwright/test'
import {
  adminApi,
  adminToken,
  appRoutes,
  env,
  gotoApp,
  loginAs,
  patternToRe,
  REGISTERED_UNCOVERED,
  routerSurfacePatterns,
} from '../fixtures/helpers'

/**
 * HORIZON D13 / REQ-01 建立,***OBSIDIAN_V1 D11 重写***:三端几何矩阵。
 *
 * 旧版三处判据缺口(业主 2026-09-22 要求⑤⑬点名「指标重叠显示」与
 * 「必须横向滑动才能看到全部指标」,而旧门禁全绿):
 *  ① 视口只有 360/390/768 —— 无 375(业主点名)、无 iPad 1024×768;
 *  ② `el.closest('[data-hscroll]')` 把**表内所有 th/td 无条件豁免**,
 *     而 Table.vue 给每张表都打了 `data-hscroll` ⇒ 溢出与重叠数学上不可见;
 *  ③ 反向断言把「表容器必须能横滚」写成**通过条件** ⇒ 门禁主动把业主抱怨
 *     的形态固化为规范。
 *
 * 新版判据(结果级):
 *  (i)  页级/内容区零横滚(保留);
 *  (ii) 越界元素扫描(保留,但白名单细化:宿主自身豁免,**其内每个 td 单独测**);
 *  (iii) **单元格零溢出**:每个 td 的 `scrollWidth ≤ clientWidth + 1`;
 *  (iv) **兄弟零相交**:同一 tr 内任意两个 td 的内容盒不得矩形相交(= 重叠);
 *  (v)   横滚宿主改**债务登记制**:凡需横滚的表必须出现在 HSCROLL_DEBT 且带理由,
 *        未登记的超宽表 = 失败(旧「必须至少有一个能横滚」断言删除);
 *  (vi) 业主点名页(UsersPage)在 375/768/1024 下**零横滚即可看全全部列**。
 *
 * 运行对象 = 引导器拉起的真实网关(rust-embed 生产 dist),禁 dev 核验。
 */

interface Viewport { width: number, height: number }
const VIEWPORTS: Viewport[] = [
  // FRANCIUM_V1 D11(令⑪):最小移动档 320 纳入矩阵。
  { width: 320, height: 568 },
  { width: 360, height: 800 },
  { width: 375, height: 667 },
  { width: 390, height: 844 },
  { width: 768, height: 1024 },
  { width: 1024, height: 768 },
  // OBSIDIAN_V2 D1:补 1280 档 —— 堆叠断点在容器 896px,只有 ≥1280 才走表格形态,
  // 「不横滑看全」必须在表格形态下也被证明(旧视口清单从未覆盖这一档)。
  { width: 1280, height: 800 },
]

/**
 * 非表格内容件的横滚登记(OBSIDIAN_V2 D1 语义收窄):
 * 旧形态允许**表格**逐条登记横滚债务 ⇒ 与业主要求①「表格尽可能不横滑」冲突,
 * 该豁免已删除(表格走 [vi] 零容忍)。仅折线图/热力图这类「数据密度决定可缩宽度」
 * 的内容件可在窄档保留横滚,且必须逐条写理由。
 */
const CONTENT_SCROLL_DEBT: Array<{ route: string, reason: string }> = [
  {
    // SILICON_V1 D1:本页随 m01 矩阵扩面首次纳入窄屏扫描(NIOBIUM D5/V123 的
    // 「新增一页必须进矩阵或显式登记」正是为此)。三枚时段柱按 TECHNETIUM 业主令②
    // 吃 `minBarWidth`(CERIUM_V1 D1 起 28px × 桶数:桌面四档全归一,只有窄档横滑
    // —— 业主令①裁定宽屏常驻横滚条不是合规形态)—— 窄档触达即单向往右滑,
    // 不是缺陷;宿主 = 图自身(`HScroll`),表格部分仍零横滚。
    route: '/rankings',
    reason: '时段柱按业主令②吃最小柱宽(28px × 桶数;CERIUM D1 桌面归一)⇒ 窄档由该宿主单向滑动,'
      + '与 /usage 趋势图「绘图地板不许压扁」同律(LUMEN V27);页级零横滚由 [i] 守住',
  },
  {
    route: '/usage',
    reason:
      '① 趋势折线图窄档需最小绘图宽度(点位×24px,地板 560),否则不可读;'
      + '② 活跃度 52 周网格 LUMEN D1 起改吃轨道地板(格 ≥10px),窄档由本容器单向滑动'
      + '(旧形态等比压成 3.5×14px 塌陷带 = 既挤压又滑不动,实测见 scripts/validation/lumen_geometry_probe.mjs)。'
      + '表格部分仍零横滚',
  },
  {
    route: '/console/usage',
    reason: '同上(全局用量页趋势图)',
  },
  {
    // NIOBIUM_V1 D5(V123)把这一页首次纳入矩阵后暴露:它与 /console/usage 吃同一张趋势卡。
    route: '/console/usage/user/:id',
    reason: '按用户看用量页与全局用量页同源(UsageTrendPanel):趋势图窄档绘图地板 560px,'
      + '按 LUMEN V27 不许压扁 ⇒ 窄档由该宿主自滚;表格部分仍零横滚',
  },
  // FERRUM_V1 D3(ADR-FR-03/11):`/console/providers/:id/models` 的登记随提供商
  // 页面族退役删除(页面已无 ⇒ 登记不得留死行;下方「债务登记不腐化」用例同判)。
]

/**
 * **表体自滚登记制**(EUROPIUM_V1 D6,第六十一次业主令④「表格列表中所有内容都禁止被截断」)。
 *
 * 旧口径「表格容器横滚**零容忍,无豁免**」在 11 列请求台账上**数学无解**:Σ 名义宽
 * ≈ 1560px 与「零截断」不可兼得。业主第六十一次令裁定该表改吃**独立横滚**
 * (见 `docs/DESIGN.md` 表格条单表例外)→ 本表 = 该例外的**唯一登记位**;
 * opt-in 结构锚 = `StackTable` 的 `wide-scroll`(host 挂 `data-wide-scroll`)。
 * 矩阵臂对「挂了该锚却未登记的页面」当场红 ⇒ 例外不得扩散;其余表仍零容忍。
 */
const TABLE_SCROLL_DEBT: Array<{ route: string, reason: string }> = [
  {
    route: '/console/usage',
    reason: '11 列请求台账(管理端):双行度量格(Token / 费用 / 延迟)不可压窄,'
      + '零截断(令④)优先于零横滚;该表 = 稠密台账,窄容器横滚而非压缩/裁切',
  },
  { route: '/console/usage/user/:id', reason: '同上(单用户台账,与全局台账同一组件)' },
  { route: '/billing', reason: '同上(用户账单台账,与全局台账同一组件)' },
]

/** 登记匹配(与 `CONTENT_SCROLL_DEBT` 同形;`:id` 段按一段路径匹配)。 */
function matchesDebt(list: Array<{ route: string }>, route: string): boolean {
  return list.some((d) => {
    if (route === d.route || route.startsWith(`${d.route}?`)) return true
    // CAESIUM D5:登记面含**参数化路由**(id 由 e2e 种子注入)⇒ `:id` 段编译为一段路径。
    if (!d.route.includes(':id')) return false
    const re = new RegExp(`^${d.route.split(':id').map(escapeRe).join('[^/]+')}(\\?.*)?$`)
    return re.test(route)
  })
}

/**
 * 内容件自滚的合法面 = **登记表本身**(每条必须写理由),不是视口宽度。
 *
 * 旧形态额外规定「width ≥ 768 一律不算登记」⇒ 52 周活跃度网格(地板 10px + 3px 间隙
 * + 刻度列 ≈ 712px 内容)在 1024 视口(主区实测 704)按设计必须自滚,却被判未登记;
 * 同一物件在 360 档登记、在 1024 档违规 = 判据与 LUMEN V27 的拍板(固定格宽 + 单向滑动)
 * 互相矛盾。网格需要滚动的临界量是**容器宽**,与视口号数无关 ⇒ 宽度闸删除,登记即合法。
 * 表格零容忍由 [vi] 独立守(那条不看本表)。
 */
function debtApplies(route: string): boolean {
  return matchesDebt(CONTENT_SCROLL_DEBT, route)
}

/** 表体自滚例外是否适用于该路由(登记面 = `TABLE_SCROLL_DEBT`)。 */
function tableScrollDebtApplies(route: string): boolean {
  return matchesDebt(TABLE_SCROLL_DEBT, route)
}

function escapeRe(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/** 路由清单 34 条,单源在 helpers(实体位由 e2e_boot 种子 id 填充;与 d01 探针共用一份,
 *  两份清单必然漂移 = 覆盖口径不一致的根因)。 */
const routes = appRoutes

/**
 * STRATUM D13(要求⑪)「桌面必须是真表」判据的作用面:业主点名的四张主表 +
 * 账单/密钥两页。只测这些页是为了让判据**可失败** —— 全站路由里含弹层内表格与
 * 侧栏折叠区,那些容器本就该走卡片档,拿它们做断言会把正确的降级也算成缺陷。
 */
const DESKTOP_TABLE_ROUTES = [
  '/console/users',
  // FERRUM_V1 D3(ADR-FR-03/11):提供商列表 / 上游模型台账两页随域退役 ⇒ 桌面真表
  // 判据面收窄到在役主表页(用户 / 平台模型 / 兑换码台账 / 全局用量 / 账单 / 密钥)。
  '/console/models/platform',
  // FERRUM_V1 D11:`/console/commerce/plans` 随订阅域物理退役(死路径)⇒
  // 桌面真表判据改锚在役兑换码台账(同族稠密表页,列面不同但同为 StackTable)。
  '/console/commerce/redeem-codes',
  '/console/usage',
  '/billing',
  '/keys',
]

/** 行内启停 Switch 的声明宽(与 `src/lib/columns.ts::KNOWN_MAX_PX.state` 同源)。 */
const SWITCH_W_PX = 32

/**
 * 「自带边界的贴片」集 = `StackTable.vue` 卡片档增长臂 `:is([data-slot=…])` 的**同一份**
 * 声明(CAESIUM D3 判据修订):CSS 认定这几件自带宽度、不随值轨生长 ⇒ 它们的**可见右缘
 * 就是自己的盒**,拿字形墨量必然内缩(Badge `px-2` = 8px)。两处必须同集:改了 CSS 的
 * 豁免集而没改这里,贴片就会集体被判「未右贴」。
 */
const CHIP_SLOTS = ['badge', 'switch', 'button', 'checkbox']

interface Offender { tag: string, cls: string, text: string, right: number, viewportRight: number }

/**
 * 越界元素扫描。
 *
 * 两条口径修正(均为实测证伪旧判据后落定):
 *  - **SVG 内部元件跳过**:`<g>/<path>` 的 `getBoundingClientRect()` 在图表动画/矩阵
 *    下会给出 1.98e12 级的假宽度(实测 `/console/usage` @1280)⇒ 它们不是可归因的
 *    几何主体;图形的真实边界由宿主自身的盒与 [i]/[vi] 判据负责。
 *  - **登记过的内容件宿主(折线图/热力图)内部不逐元素计越界**:其内容有最小绘图宽度,
 *    按设计就要横滚;该形态的合法性由 CONTENT_SCROLL_DEBT 登记表(必须写理由)与
 *    [v] 的未登记即失败共同兜底 —— 旧版用 `rect.right <= host.scrollWidth`
 *    比较「视口坐标」与「宽度」,量纲不同 ⇒ 恒不成立(52 个假阳性即此)。
 */
async function scanOffenders(page: Page, hostExempt: boolean, wideHostExempt = false): Promise<Offender[]> {
  return page.evaluate(({ exempt, wideExempt }: { exempt: boolean, wideExempt: boolean }) => {
    const vw = window.innerWidth
    const out: Offender[] = []
    for (const el of [...document.querySelectorAll('body *')] as HTMLElement[]) {
      if (el.ownerSVGElement) continue
      const rect = el.getBoundingClientRect()
      if (rect.width === 0 && rect.height === 0) continue
      if (rect.right <= vw + 1) continue
      if (el.hasAttribute('data-hscroll')) continue
      // FERRUM_V1 D1(实测修订):**已登记**的 `wide-scroll` 表体宿主内部不逐元素计
      // 越界 —— 台账族(usage/billing)按设计自滚(|Σ基宽| > 容器),「例外不得扩散」
      // 由 [xviii] 的登记制独立守(未登记页挂了锚 = 红)。旧形态把宽表内部全部判越界
      // ⇒ @1024/1280 实测 59–91 个假阳性(表在设计内自滚,页级零横滚由 [i] 守)。
      if (wideExempt && el.closest('[data-hscroll][data-wide-scroll]')) continue
      // SILICON_V1 D1(第四十二次后令①):生态流动墙内容**故意**宽于视口(无缝滚动的
      // 前提),由 `data-marquee-wall` 层的 `overflow-hidden` 裁掉。它与图表的
      // `data-hscroll` 同族(登记过的可越界内容件)但不同形 —— 它不产生滚动条,
      // 故不挂 data-hscroll 锚。页级零横滚由 [i] 与本层的裁切共同守住,
      // 此处只免「内容件内部」(与 [iii] 对表体的处理同律)。
      if (el.closest('[data-marquee-wall]')) continue
      // SILICON_V1 D1:`sr-only`(读屏等值文本轨)是**被 clip-path 折叠为 1px** 的
      // 不可见元素,不参与视觉布局 —— 实测 @360 排行榜三张 sr 表 right=362 > vw=360,
      // 而用户侧零可见影响(页级横滚 0,由 [i] 守住;表体由 [iii] 守住)。
      // 把它判红会逼人给不可见元素加容器,那是把判据误用在非视觉面上。
      if (el.closest('.sr-only')) continue
      // LUMEN D6(要求⑤):弹层豁免撤销。旧实现 `if (el.closest('[role=dialog]')) continue`
      // 把**全部弹层**关在几何门禁之外(MD-1 盲点)—— 而凭据/端点的增改弹层正是表单最密的地方。
      if (exempt && el.closest('[data-hscroll]:not([data-slot="table-container"])')) continue
      out.push({
        tag: el.tagName.toLowerCase(),
        cls: el.getAttribute('class') ?? '',
        text: (el.textContent ?? '').trim().slice(0, 60),
        right: Math.round(rect.right),
        viewportRight: vw,
      })
    }
    return out
  }, { exempt: hostExempt, wideExempt: wideHostExempt })
}

/** 表体几何:单元格溢出 + 兄弟内容盒相交 + 横滚宿主分型(表格零容忍 / 内容件登记制)。 */
async function scanTableGeometry(page: Page) {
  // 常量经 evaluate 入参注入(闭包看不到模块作用域 = 本仓既有教训)
  return page.evaluate(({ switchW, chipSlots }: { switchW: number, chipSlots: string[] }) => {
    const norm = (v: string) => (v === 'start' ? 'left' : v === 'end' ? 'right' : v)
    /**
     * FERRUM_V1 D1(第八十次业主令①):单格**可见墨迹右延**(相对内容盒左缘)。
     * 文本节点 Range 几何 + 原子件盒右缘,最后与内容盒右缘取 min(= 被裁切后可见)。
     * 与 `StackTable.vue::cellInkWidth` 同式(那边不裁切 = 量期望宽;这边裁切 = 量渲染真相)。
     */
    const cellInk = (el: HTMLElement): number => {
      const rect = el.getBoundingClientRect()
      const cs = getComputedStyle(el)
      const contentLeft = rect.left + (Number.parseFloat(cs.paddingLeft) || 0)
      const contentRight = rect.right - (Number.parseFloat(cs.paddingRight) || 0)
      let right = contentLeft
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, {
        acceptNode(node) {
          const p = (node as Text).parentElement
          return p && p.closest('.sr-only') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT
        },
      })
      const range = document.createRange()
      for (let n = walker.nextNode(); n; n = walker.nextNode()) {
        range.selectNodeContents(n)
        const r = range.getBoundingClientRect()
        if (r.width > 0 && r.right > right) right = r.right
      }
      for (const chip of el.querySelectorAll<HTMLElement>('[data-slot="badge"],[data-slot="switch"],[data-slot="button"],[data-slot="checkbox"],svg,img')) {
        const r = chip.getBoundingClientRect()
        if (r.width > 0 && r.right > right) right = r.right
      }
      return Math.min(right, contentRight) - contentLeft
    }
    const overflow: string[] = []
    const intersect: string[] = []
    const misalign: string[] = []
    // STRATUM D10(要求⑧⑨):卡片档值右贴 / 操作格右上;以及「卡片档表数」(要求⑪ [xi] 用)
    const stackedLeft: string[] = []
    const actionLow: string[] = []
    // CAESIUM D2(要求②):活跃度板块「一体」与月份刻度不被裁
    const sheet: string[] = []
    let sheetChecked = 0
    // CHROMA D1/D3:卡片档控件拉伸 + 宽档值轨左贴
    const stretched: string[] = []
    const valueRight: string[] = []
    // CHROMA D2(要求②「表格右侧有空白，应当利用上」)的结果判据:
    // 真表档下**末列墨迹右缘**必须贴到格内容盒右缘(改前实测留 60px 空白带)。
    const rightBand: string[] = []
    let controlsChecked = 0
    let kvValueChecked = 0
    // NEPTUNIUM_V1 D4b/D4c(令⑤):含 KvRow 的格**不再整格豁免** —— 键左贴 / 值右贴 /
    // 多值块独占整行三条各有专账(旧形态整格 return,判据无从落点)。
    const kvIssues: string[] = []
    let kvRowChecked = 0
    let stackedInkChecked = 0
    let bandChecked = 0
    let stackedTables = 0
    // FERRUM_V1 D1(第八十次业主令①;ADR-FR-01):相邻两列**内容墨距**区间(INV-FR-01 ③)
    const contentGap: string[] = []
    let gapChecked = 0
    for (const tr of [...document.querySelectorAll('tbody tr')] as HTMLElement[]) {
      const tds = [...tr.children] as HTMLElement[]
      const boxes: Array<{ el: HTMLElement, r: DOMRect, i: number }> = []
      tds.forEach((td, i) => {
        // CLARITY D8(要求⑦/T-16)判据修订:旧口径比的是 **border box** + 1px 容差,
        // 于是「墨迹挤进右内边距区并被 overflow-hidden 裁掉」这一档完全不可见
        // (19 字时间戳字形实测 137.9px,而 md 档 144px 的内容盒只有 128px)。
        // 新口径一律比 **内容盒**(border box 减左右内边距),且子元素与裸文本
        // 两条分支同判(旧文本分支挂在 `kids.length === 0` 的 else-if 上,包一层
        // span 即整格免检)。
        const box = td.getBoundingClientRect()
        const st = getComputedStyle(td)
        const padL = Number.parseFloat(st.paddingLeft) || 0
        const padR = Number.parseFloat(st.paddingRight) || 0
        const contentLeft = box.left + padL
        const contentRight = box.right - padR
        const kids = [...td.children] as HTMLElement[]
        const rects = kids.map(k => k.getBoundingClientRect())
        if (kids.length === 0) {
          const r = document.createRange()
          r.selectNodeContents(td)
          rects.push(r.getBoundingClientRect())
        }
        const spills = rects.filter(r => r.right > contentRight + 1 || r.left < contentLeft - 1)
        if (spills.length > 0) {
          overflow.push(`td[${i}] ${spills.length} 处墨迹越出内容盒(+${Math.round(Math.max(...spills.map(s => s.right - contentRight)))}px) "${(td.textContent ?? '').trim().slice(0, 24)}"`)
        }
        const inner = td.firstElementChild as HTMLElement | null
        if (inner) boxes.push({ el: inner, r: inner.getBoundingClientRect(), i })
      })
      for (let a = 0; a < boxes.length; a++) {
        for (let b = a + 1; b < boxes.length; b++) {
          const ix = Math.min(boxes[a].r.right, boxes[b].r.right) - Math.max(boxes[a].r.left, boxes[b].r.left)
          const iy = Math.min(boxes[a].r.bottom, boxes[b].r.bottom) - Math.max(boxes[a].r.top, boxes[b].r.top)
          if (ix > 1 && iy > 1) {
            intersect.push(`td[${boxes[a].i}]×td[${boxes[b].i}] 相交 ${ix.toFixed(1)}px`)
          }
        }
      }
    }
    // 业主要求⑤的结果级判据:逐列比较**表头与单元格的 computed text-align**。
    for (const table of [...document.querySelectorAll('[data-slot="table"]')] as HTMLElement[]) {
      const heads = [...table.querySelectorAll('[data-slot="table-head"]')] as HTMLElement[]
      const bodyRow = table.querySelector('[data-slot="table-body"] [data-slot="table-row"]') as HTMLElement | null
      if (heads.length === 0 || !bodyRow) continue
      const cells = [...bodyRow.children] as HTMLElement[]
      // LUMEN D3(要求②):堆叠档(表头隐藏)旧版整体 `continue` ⇒ 「值置右」与
      // 「零手写标签」两条在窄档完全无判据。现改走堆叠支:单元格必须携带
      // `data-col-label`(有名)且 `data-col-align` 必须等于同列表头的对齐(同源)。
      if (heads[0]!.getBoundingClientRect().width === 0) {
        // NEPTUNIUM_V1 D4(第七十四次业主令⑤):键值侧向 = **单一契约**「键置左、值置右」,
        // 逃逸位 `data-kv-side` 已物理退役 ⇒ 此处不再分向,恒判「键左值右」的渲染真相。
        // (侧向的静态单源判据住 `metrics.spec`;本件验结果级几何。)
        cells.forEach((td, i) => {
          const th = heads[i]
          if (!th) return
          // LUMEN D10 + **NEPTUNIUM_V1 D4b(令⑤)**:自带名的多指标格不判 `data-col-label` /
          // `::before`(它的名由格内真元素承载,那两根轴对它本无指称对象),但
          // **键/值侧向照判** —— 旧形态在此 `return` 整格 = 整格豁免,业主点名的
          // 「详情」正好落在盲区里(审计 T-07);且下方那段 KvRow 判断因此是**死代码**。
          // NEPTUNIUM_V1 D4b：墨缘量取件**必须先于**下方 KvRow 分支声明 ——
          // 旧形态把它留在后文 ⇒ KvRow 分支一引用就 `Cannot access 'inkEdges'
          // before initialization`（TDZ），整条路由矩阵用例在 evaluate 里直接炸
          // （实测 9 条红；教训：把判据块搬进函数体内时，声明序也是判据的一部分）。
          const inkEdges = (el: Element): { left: number, right: number } | null => {
            const range = document.createRange()
            range.selectNodeContents(el)
            const boxes = [...range.getClientRects()].filter(b => b.width > 1 || b.height > 1)
            if (boxes.length === 0) return null
            return { left: Math.min(...boxes.map(b => b.left)), right: Math.max(...boxes.map(b => b.right)) }
          }
          const kvRows = [...td.querySelectorAll<HTMLElement>('[data-slot="kv-row"]')]
          // STRATUM D10:行首**控件格**(勾选 / 操作)按角色免名 —— 它不是「键 + 值」
          // 数据行,身份由位置 + `aria-label` 承载。免役依据是声明的角色属性,
          // 不是「这条判据不好过」;数据格仍必须有名。
          if (td.hasAttribute('data-col-check') || td.hasAttribute('data-col-action')) return
          if (kvRows.length > 0) {
            // D4c:带 KvRow 的格 = 纵向堆叠,每枚独占整行(旧形态 `nowrap` 下并排各占半行,
            // 值右缘停在格中缝 —— 实测 338px 格 → 157px×2)。
            const tdBox = td.getBoundingClientRect()
            const tdCs = getComputedStyle(td)
            const kvContentLeft = tdBox.left + (Number.parseFloat(tdCs.paddingLeft) || 0)
            const kvContentRight = tdBox.right - (Number.parseFloat(tdCs.paddingRight) || 0)
            kvRows.forEach((kv, r) => {
              const box = kv.getBoundingClientRect()
              if (kvRows.length > 1) {
                if (box.width < (kvContentRight - kvContentLeft) - 2) {
                  kvIssues.push(`col[${i}] kv-row[${r}] 未独占整行(宽 ${box.width.toFixed(1)} < 格内容 ${(kvContentRight - kvContentLeft).toFixed(1)})`)
                }
                if (r > 0) {
                  const prev = kvRows[r - 1]!.getBoundingClientRect()
                  if (box.top < prev.bottom - 1) kvIssues.push(`col[${i}] kv-row[${r}] 未纵向堆叠(top ${box.top.toFixed(1)} < 前枚 bottom ${prev.bottom.toFixed(1)})`)
                }
              }
              const labelEl = kv.querySelector<HTMLElement>('.kv-label')
              const valueEl = kv.querySelector<HTMLElement>('.kv-value')
              const labelInk = labelEl ? inkEdges(labelEl) : null
              if (labelInk && labelInk.left - kvContentLeft > 2) {
                kvIssues.push(`col[${i}] kv-row[${r}] 键未左贴(差 ${(labelInk.left - kvContentLeft).toFixed(1)}px)「${(labelEl?.textContent ?? '').trim()}」`)
              }
              const valueInk = valueEl ? inkEdges(valueEl) : null
              if (valueInk && kvContentRight - valueInk.right > 2) {
                kvIssues.push(`col[${i}] kv-row[${r}] 值未右贴(差 ${(kvContentRight - valueInk.right).toFixed(1)}px)`)
              }
              kvRowChecked++
            })
            return
          }
          const label = (td.dataset.colLabel ?? '').trim()
          if (!label) {
            misalign.push(`stacked col[${i}] 缺 data-col-label(堆叠档无名可看 = 要求①)`)
            return
          }
          const want = norm(getComputedStyle(th).textAlign)
          const got = norm(td.dataset.colAlign ?? (getComputedStyle(td).textAlign))
          if (want !== got) {
            misalign.push(`stacked col[${i}] td[data-col-align]=${got} ≠ th=${want} "${label}"`)
          }
          // ── IODINE_V1 D8（令⑧）：标签在上、值在下左贴；身份头/状态带不参与 ──
          const tdRect = td.getBoundingClientRect()
          const tdCs = getComputedStyle(td)
          const contentLeft = tdRect.left + (Number.parseFloat(tdCs.paddingLeft) || 0)
          if (!td.hasAttribute('data-col-identity') && td.getAttribute('data-col-kind') !== 'state') {
            const pseudoOrder = getComputedStyle(td, '::before').order
            if (pseudoOrder !== '-1') {
              misalign.push(`stacked col[${i}] "${label}" ::before.order=${pseudoOrder}(应为 -1:标签在上)`)
            }
            const judgeValueLeft = (carrier: Element | null, what: string) => {
              if (!carrier) return
              const boxes: number[] = []
              const ink = inkEdges(carrier)
              if (ink !== null) boxes.push(ink.left)
              if (chipSlots.includes(carrier.dataset.slot ?? '')) boxes.push(carrier.getBoundingClientRect().left)
              for (const chip of [...carrier.querySelectorAll<HTMLElement>('[data-slot]')]) {
                if (!chipSlots.includes(chip.dataset.slot ?? '')) continue
                const r = chip.getBoundingClientRect()
                if (r.width > 1 && r.height > 1) boxes.push(r.left)
              }
              if (boxes.length === 0) return
              const vl = Math.min(...boxes)
              if (vl - contentLeft > 2) {
                stackedLeft.push(`${what} 墨迹未左贴(差 ${(vl - contentLeft).toFixed(1)}px)`)
              }
              stackedInkChecked++
            }
            judgeValueLeft(td, `col[${i}] "${label}" 值簇`)
          }
          // ── CHROMA D1(业主要求①「徽标/开关被无限拉长」)──
          // 旧形态卡片档把格的**全部**非 KvRow 直接子项施加 `flex:1 1 auto`,
          // 于是自带宽度的控件(badge `w-fit` / switch `w-8`)被拉到整行宽。
          // (旧 `stackedLeft` 量盒右缘时被拉长的盒恰好通过 = 空转;CAESIUM D3 起
          // 那条臂改量墨迹,故此处必须另立**宽度**判据,两条各测一件事。)
          // 故本臂量**实宽**:Switch 恒 32px(与 `columns.ts::KNOWN_MAX_PX.state` 同源),
          // 其余控件不得吃掉格宽 60% 以上。勾选/操作格按角色豁免(其控件本就读宽度)。
          const cs = getComputedStyle(td)
          const tdContent = tdRect.width - (Number.parseFloat(cs.paddingLeft) || 0) - (Number.parseFloat(cs.paddingRight) || 0)
          for (const ctl of [...td.querySelectorAll<HTMLElement>('[data-slot="switch"],[data-slot="badge"],[data-slot="button"],[data-slot="checkbox"],[data-slot="select-trigger"]')]) {
            if (ctl.closest('[data-slot="kv-row"]')) continue
            const cw = ctl.getBoundingClientRect().width
            if (cw === 0) continue
            controlsChecked++
            // WO-154 令④:控件列文案可见判据 —— 触发器把文案裁掉时 `Range` 墨宽
            // 仍为全宽(裁切是绘制期),故比「墨迹 ⇄ 触发器内容盒」；旧 112px +
            // truncate 形态在此恒红(列塌到表头墨宽、文字区≈4px)。
            if (ctl.dataset.slot === 'select-trigger') {
              const range = document.createRange()
              range.selectNodeContents(ctl)
              const ink = range.getBoundingClientRect()
              const ts = getComputedStyle(ctl)
              const box = ctl.getBoundingClientRect()
              const inner = box.left + (Number.parseFloat(ts.paddingLeft) || 0)
              const innerRight = box.right - (Number.parseFloat(ts.paddingRight) || 0)
              if (ink.width > 0 && (ink.right > innerRight + 1 || ink.left < inner - 1)) {
                stretched.push(`col[${i}] "${label}" select 文案越出触发器内容盒(墨 ${ink.width.toFixed(1)}px ⇄ 盒 ${(innerRight - inner).toFixed(1)}px)`)
              }
            }
            if (ctl.dataset.slot === 'switch') {
              if (Math.abs(cw - switchW) > 1) {
                stretched.push(`col[${i}] "${label}" Switch 被拉长 ${cw.toFixed(1)}px(应 ${switchW}px)`)
              }
            }
            // 状态/操作/勾选格按角色不参与「≤60% 格宽」判据：它们的格宽由控件
            // 自身实宽定义（非拉伸）。Switch 的 32px 精确判据仍在上方。
            // 两列网格里 data 格更窄：只判「控件吃满格内容」（=被拉伸），
            // 不再用旧宽档的 60% 比例（42px 徽标在 62px 格内是自然宽度）。
            // CHROMA D1 判据细化(归因=测量失真):「吃满格内容」仅当**内容被裁**
            // 时才是拉伸缺陷 —— 自然宽控件恰与格内容等宽(实测 /console/models
            // 卡片档 98px 徽标 = 98px 格:scrollWidth = clientWidth,全值可见)是
            // 巧合非拉伸,计入 = 假红;真拉伸(自然宽 > 格内容)必有
            // scrollWidth > clientWidth,仍恒红。Switch 精确判据不受本细化影响。
            else if (
              td.getAttribute('data-col-kind') !== 'state'
              && tdContent > 64
              && cw >= tdContent - 2
              && ctl.scrollWidth > ctl.clientWidth + 1
            ) {
              stretched.push(`col[${i}] "${label}" ${ctl.dataset.slot} 被拉长 ${cw.toFixed(1)}px(格内容 ${tdContent.toFixed(1)}px)`)
            }
          }
        })
        // ── STRATUM D10(业主要求⑨「更多按钮放右上角」)──
        // CHROMIUM_C-1:`data-col-action` 现由 `syncColumns` **给 th 与 td 同批写入**
        // (否则宽档表头与单元格对齐分叉,`[vii]` 同源判据破)⇒ 原选择器会先命中
        // 卡片档里 `display:none` 的**表头格**(全零 rect ⇒ top 差 -344px、右缘差 317px)。
        // 本臂原意就是量「表体行的操作格」,故把作用域写死到 body —— 判据跟着载体改,
        // 不是放宽:仍量同一行、同一右缘基准。
        const actionCell = table.querySelector('[data-slot="table-body"] [data-slot="table-row"] [data-col-action]') as HTMLElement | null
        const row = table.querySelector('[data-slot="table-body"] [data-slot="table-row"]') as HTMLElement | null
        if (actionCell && row) {
          const ar = actionCell.getBoundingClientRect()
          const rr = row.getBoundingClientRect()
          // 右缘基准 = 行**内容盒**右缘(卡片有 0.625rem 内边距 + 1px 边框;
          // 旧口径比 border box ⇒ 正确的贴边布局恒差 11px,同 [iii] 的内容盒教训)
          const rs = getComputedStyle(row)
          const rowContentRight = rr.right
            - (Number.parseFloat(rs.paddingRight) || 0)
            - (Number.parseFloat(rs.borderRightWidth) || 0)
          if (ar.top - rr.top > 24 || Math.abs(rowContentRight - ar.right) > 2) {
            actionLow.push(`操作格未归位右上(top+${(ar.top - rr.top).toFixed(1)}px, 内容盒右缘差 ${(rowContentRight - ar.right).toFixed(1)}px)`)
          }
        }
        stackedTables++
        continue
      }
      heads.forEach((th, i) => {
        const td = cells[i]
        if (!td) return
        const a = norm(getComputedStyle(th).textAlign)
        const b = norm(getComputedStyle(td).textAlign)
        if (a !== b) misalign.push(`col[${i}] th=${a} td=${b} "${(th.textContent ?? '').trim().slice(0, 16)}"`)
      })
      // ── BROMINE_V1 D1 改判（令③④；ADR-BR-01）：v4 富余只在 data 列间均分。
      //    判据 = ① 任意列墨距 ≥16；② 控件列（data-col-kind=state）墨距 ≤19；
      //    （data 列 share 均分/极差由 j19 探针守；m01 只守「不挤在一起」与控件列契约。）
      //    常数与 `webui/src/lib/colWidth.ts` 同源（px-2 ⇒ 8/侧;ε=2;下界 56）。
      {
        const GAP_MIN = 16
        const MIN_CONTENT_PX = 56
        const inkByCol = heads.map(() => 0)
        // FERRUM_V1 D1(实测修订):取样面 = **全表表体**(与 `StackTable::measureValueInk`
        // 同源:逐格实测值墨、按列取大)—— 旧形态只量**首行** ⇒ 某列的最宽值不在首行时,
        // 其列宽(按全表墨宽派生)被误判成「留白过大」(model-vendor-rules /
        // platform-account / mail 实测 102–161px 假阳性;同列全表口径 = 37–73px 合规)。
        for (const tr of [...table.querySelectorAll<HTMLElement>('[data-slot="table-body"] [data-slot="table-row"]')]) {
          const tds = [...tr.children] as HTMLTableCellElement[]
          tds.forEach((cell, i) => {
            if (i >= heads.length || cell.colSpan > 1) return
            inkByCol[i] = Math.max(inkByCol[i] ?? 0, cellInk(cell))
          })
        }
        heads.forEach((th, i) => {
          inkByCol[i] = Math.max(inkByCol[i] ?? 0, cellInk(th))
        })
        for (let i = 0; i < heads.length - 1; i++) {
          const label = (heads[i]!.textContent ?? '').trim()
          if (!label) continue
          const gap = heads[i]!.getBoundingClientRect().width - Math.max(inkByCol[i] ?? 0, MIN_CONTENT_PX)
          gapChecked++
          const kind = heads[i]!.getAttribute('data-col-kind')
          if (kind === 'state' || kind === 'check' || kind === 'action') {
            // 控件列宽 = 实测控件簇 + padding（j19/t04 守），不套 data 内容下界。
            continue
          }
          if (gap < GAP_MIN - 1) contentGap.push(`col[${i}] "${label}" 内容墨距 ${gap.toFixed(1)}px < ${GAP_MIN}`)
        }
      }
      // ── CHROMA D2(业主要求②「表格右侧有空白，应当利用上」)──
      // 实测根因:`table-layout:fixed` + `w-full` 下 Chromium 把富余**摊给所有列**
      // (896px 容器内 176 档实得 255px)⇒ 「表体没吃满容器」这种判据恒真、必空转;
      // 真正的缺陷是末列内容左贴,在整表右缘留下一条空白带(徽标列实测 60px)。
      // 故判据 = 末列**墨迹右缘**贴格内容盒右缘(≤2px),量结果不量 class。
      {
        const last = cells[cells.length - 1]
        // CHROMIUM_C-1:文本一律左贴 ⇒ 「右缘空白带」只对**行尾归位带**(操作列)成立。
        // 文本末列的左贴使右缘自然参差,那是左对齐表格的固有形态,不再判为缺陷。
        if (last && last.dataset.colAction !== undefined) {
          const st = getComputedStyle(last)
          const contentRight = last.getBoundingClientRect().right - (Number.parseFloat(st.paddingRight) || 0)
          const inkEl = (last.lastElementChild ?? last) as HTMLElement
          // 空格(无行操作的锁定行 / 无徽标的状态位)不参与「吃满右缘」判定:
          // 没有墨迹就没有「带」可言,量它只会造出假阳性。
          if (!(inkEl.textContent ?? '').trim()) { /* 空末列:跳过 */ }
          else {
          const r = document.createRange()
          r.selectNodeContents(inkEl)
          const inkRight = Math.max(r.getBoundingClientRect().right, inkEl.getBoundingClientRect().right)
          if (inkRight > 0) {
            bandChecked++
            if (contentRight - inkRight > 2) {
              rightBand.push(`末列未吃满右缘(空白带 ${(contentRight - inkRight).toFixed(1)}px)`)
            }
          }
          }
        }
      }
      // ── CHROMA D3(业主要求③「表格内容文本要左对齐」)──
      // 宽档 KvRow 值轨的**墨迹左缘**必须贴格内容盒左缘(旧形态 `justify-end` 把
      // 用户名/邮箱/计划名推到格右缘,业主判「严重不符合规范」)。量墨而非量 class:
      // `justify-content` 是机制,「内容在左」才是业主看到的结果。
      // 数值/日期列不走本判据(它们不用 KvRow,右贴由 [vii] 的同源性守)。
      for (const td of cells) {
        const value = td.querySelector<HTMLElement>('.kv-value')
        if (!value) continue
        const range = document.createRange()
        range.selectNodeContents(value)
        const ink = range.getBoundingClientRect()
        if (ink.width === 0) continue
        kvValueChecked++
        const st = getComputedStyle(td)
        const contentLeft = td.getBoundingClientRect().left + (Number.parseFloat(st.paddingLeft) || 0)
        if (ink.left - contentLeft > 2) {
          valueRight.push(`宽档 KvRow 值未左贴(墨左 ${ink.left.toFixed(1)} vs 格内容左 ${contentLeft.toFixed(1)})`)
        }
      }
    }
    // ── CAESIUM D2(业主要求②「整个内容是一体的,滑动整体一并滑;双数月份被截断」)──
    // 判据两件:① **盒必须覆盖自身墨迹**(旧形态内壳 w-full ⇒ 月份行与图例停在
    // 容器宽,只有方块在滑 = 业主所见「不是整体」);② 每枚月份刻度**不得被任何祖先
    // 横向裁掉**(旧形态 10px 地板格 × overflow-hidden ⇒ 两位数月份缺右半)。
    for (const shell of [...document.querySelectorAll('[data-hscroll] > div')] as HTMLElement[]) {
      // WO-153:刻度定位的**序列化形态**随浏览器/框架变 —— 同时绑定 grid-column 与
      // grid-row 时 Chrome 会把内联样式归一成 `grid-area` 简写 ⇒ 只认 grid-column 的
      // 选择器会量到 0 枚(判据空转 = 假红,实测 2026-11-26)。两种形态都收。
      // 精确到「活跃度内容网格里的 aria-hidden 刻度 span」(月刻度 + 星期刻度);
      // 不用 grid-area 泛匹配 —— 数据格同用简写,会把方块当刻度算进来。
      const ticks = [
        ...shell.querySelectorAll<HTMLElement>(
          '[data-testid="activity-content"] > span[aria-hidden="true"]',
        ),
      ]
      if (ticks.length === 0) continue
      const shellRect = shell.getBoundingClientRect()
      if (Math.abs(shellRect.width - shell.scrollWidth) > 2) {
        sheet.push(`内壳盒宽 ${shellRect.width.toFixed(1)} != 内容宽 ${shell.scrollWidth}(图例/刻度不随内容走)`)
      }
      if (shell.querySelector('.sticky')) sheet.push(`盒内有吸附列 = 两套坐标(一并滑动不成立)`)
      for (const t of ticks) {
        const tr = t.getBoundingClientRect()
        if (tr.width < 8) { sheet.push(`刻度 ${t.textContent} 盒仅 ${tr.width.toFixed(1)}px(不足以承载两位数字)`); continue }
        const range = document.createRange()
        range.selectNodeContents(t)
        const ink = range.getBoundingClientRect()
        let anc: HTMLElement | null = t.parentElement
        while (anc && anc !== shell.parentElement) {
          const ov = getComputedStyle(anc).overflowX
          if ((ov === 'hidden' || ov === 'clip') && ink.right > anc.getBoundingClientRect().right + 1) {
            sheet.push(`刻度 ${t.textContent} 被祖先 overflow-x:${ov} 裁掉`)
            break
          }
          anc = anc.parentElement
        }
        if (ink.right > tr.right + 1) sheet.push(`刻度 ${t.textContent} 墨迹 ${ink.right.toFixed(1)} 越出自身格 ${tr.right.toFixed(1)}`)
        sheetChecked++
      }
    }
    const hosts = [...document.querySelectorAll('[data-hscroll]')] as HTMLElement[]
    // FERRUM_V1 D1(实测修订):`wide-scroll` **锚**的普查面 = 挂锚的全部宿主(与当下是否
    // 真的滚出无关)。旧形态只在 `sw-cw>1` 的宿主里找 wide ⇒ 计划宽恰好 = 容器宽时
    // (表未超宿主)锚可见而判据不可见 = 未登记例外零成本溜过(ModelCatalogPage 实测即此)。
    const wideAnchors = hosts.filter(h => h.hasAttribute('data-wide-scroll')).length
    const scrolling = hosts
      .map((h, i) => ({
        i,
        sw: h.scrollWidth,
        cw: h.clientWidth,
        // 表格容器 = 要求①硬判据;其余(折线图/热力图等内容件)= 登记制
        table: h.dataset.slot === 'table-container',
        // EUROPIUM_V1 D6:请求台账的独立横滚宿主(`StackTable` 的 `wide-scroll` opt-in)
        wide: h.hasAttribute('data-wide-scroll'),
      }))
      .filter(h => h.sw - h.cw > 1)
    return {
      rowCount: document.querySelectorAll('tbody tr').length + document.querySelectorAll('[data-testid^="user-mobile-"]').length,
      overflow: overflow.slice(0, 8),
      overflowCount: overflow.length,
      intersect: intersect.slice(0, 8),
      intersectCount: intersect.length,
      misalign: misalign.slice(0, 8),
      misalignCount: misalign.length,
      stackedLeft: stackedLeft.slice(0, 8),
      stackedLeftCount: stackedLeft.length,
      stackedInkChecked,
      actionLow: actionLow.slice(0, 4),
      actionLowCount: actionLow.length,
      stretched: stretched.slice(0, 8),
      stretchedCount: stretched.length,
      controlsChecked,
      valueRight: valueRight.slice(0, 8),
      valueRightCount: valueRight.length,
      kvValueChecked,
      kvIssues: kvIssues.slice(0, 8),
      kvIssuesCount: kvIssues.length,
      kvRowChecked,
      rightBand: rightBand.slice(0, 8),
      rightBandCount: rightBand.length,
      bandChecked,
      // FERRUM_V1 D1:相邻内容墨距区间(逐表逐对)
      contentGap: contentGap.slice(0, 8),
      contentGapCount: contentGap.length,
      gapChecked,
      stackedTables,
      sheet: sheet.slice(0, 6),
      sheetCount: sheet.length,
      sheetChecked,
      tableScrolling: scrolling.filter(h => h.table && !h.wide),
      contentScrolling: scrolling.filter(h => !h.table && !h.wide),
      // EUROPIUM_V1 D6:请求台账独立横滚宿主(`wide-scroll` opt-in)= 登记制
      wideScrolling: scrolling.filter(h => h.wide),
      // FERRUM_V1 D1:宽表锚普查(不依赖滚动状态;[xviii] 的判据面)
      wideAnchors,
    }
  }, { switchW: SWITCH_W_PX, chipSlots: CHIP_SLOTS })
}

for (const vp of VIEWPORTS) {
  test.describe(`viewport ${vp.width}x${vp.height}`, () => {
    test.use({ viewport: vp })

    // 标题不写死条数(CLARITY D6:路由矩阵随功能面变动,数字写死 = 必然漂移的假契约);
    // 覆盖面由下方下限自证,矩阵缩水即红测。
    test('全站路由矩阵:零横滚 + 零溢出 + 零重叠 + 横滚宿主须已登记', async ({ page }) => {
      expect(routes().length, '路由矩阵下限(缩水即覆盖丢失)').toBeGreaterThanOrEqual(30)
      test.setTimeout(300_000)
      const failures: string[] = []
      // 自证下限(CHROMA D1/D3):两条新判据必须真的量到东西,
      // 否则「零违规」只是扫描面为空的假绿(本仓既有教训:扫描器自证)。
      let controlChecks = 0
      let kvChecks = 0
      let kvRowChecks = 0
      let stackedInkChecks = 0
      let sheetChecks = 0
      let bandChecks = 0
      // FERRUM_V1 D1:相邻内容墨距判据的落点计数([xix] 自证)
      let gapChecks = 0
      // 本轮是否真的出现过卡片档表(= 容器 < 736 的表数);决定 [xii] 下限是否适用
      let cardTables = 0
      for (const route of routes()) {
        await gotoApp(page, route)
        await page.waitForLoadState('load')
        await page.waitForTimeout(400)
        // UNTRITRIUM 批3 C1(WO-131 T2 令②):全局用量页 Tab 化(board/logs/daily)——
        // 桌面真表判据 [xi] 的锚(调用台账)随载体入 logs Tab(非缺省)⇒ 先切 Tab 再锚;
        // 其余路由不动(兑换码台账仍住 commerce 缺省 codes 档,redirect 落点同页)。
        if (route === '/console/usage') await page.getByTestId('usage-tab-logs').click()

        // (i) 页级/内容区零横滚
        const scroll = await page.evaluate(() => {
          const de = document.documentElement
          const main = document.querySelector('main')
          return {
            deOverflow: de.scrollWidth - de.clientWidth,
            mainOverflow: main ? main.scrollWidth - main.clientWidth : null,
          }
        })
        if (scroll.deOverflow > 0) {
          failures.push(`[i] ${route} @${vp.width}: documentElement 横滚 +${scroll.deOverflow}px`)
        }
        if (scroll.mainOverflow !== null && scroll.mainOverflow > 0) {
          failures.push(`[i] ${route} @${vp.width}: main 内容区横滚 +${scroll.mainOverflow}px`)
        }

        // (ii) 越界元素扫描(登记过的内容件宿主内部按设计可超出视口;
        //      FERRUM_V1 D1:已登记的宽表宿主内部同免 —— 判据见 scanOffenders 注释)
        const offenders = await scanOffenders(page, debtApplies(route), tableScrollDebtApplies(route))
        if (offenders.length > 0) {
          const detail = offenders.slice(0, 5).map(o =>
            `<${o.tag} class="${o.cls}"> "${o.text}" right=${o.right}>vw=${o.viewportRight}`,
          ).join('\n    ')
          failures.push(`[ii] ${route} @${vp.width}: ${offenders.length} 个越界元素\n    ${detail}`)
        }

        // (iii)(iv)(v) 表体几何
        const geo = await scanTableGeometry(page)
        if (geo.overflowCount > 0) {
          failures.push(`[iii] ${route} @${vp.width}: ${geo.overflowCount} 个单元格内容溢出(应经 TruncatedText 截断)\n    ${geo.overflow.join('\n    ')}`)
        }
        if (geo.intersectCount > 0) {
          failures.push(`[iv] ${route} @${vp.width}: ${geo.intersectCount} 处兄弟单元格重叠(业主要求⑤症状)\n    ${geo.intersect.join('\n    ')}`)
        }
        for (const h of geo.tableScrolling) {
          failures.push(`[vi] ${route} @${vp.width}: 表格容器横滚 ${h.sw}>${h.cw}(业主要求①零容忍,无豁免)`)
        }
        if (geo.misalignCount > 0) {
          failures.push(`[vii] ${route} @${vp.width}: ${geo.misalignCount} 列表头/单元格对齐不一致:${geo.misalign.join('; ')}`)
        }
        for (const h of geo.contentScrolling) {
          if (!debtApplies(route)) {
            failures.push(`[v] ${route} @${vp.width}: 非表格横滚宿主 #${h.i}(${h.sw}>${h.cw})未登记`)
          }
        }
        // [xviii] EUROPIUM_V1 D6(令④):请求台账独立横滚 = **登记制** —— 页面挂了
        // `wide-scroll` 锚却未登记 ⇒ 红(例外不得扩散);已登记路由仍须由
        // [iii]/[x]/[xiii] 保证格内零裁切与值贴右。
        // FERRUM_V1 D1(实测修订):判据面 = **锚本身**(`wideAnchors`),不再要求
        // 宿主「当下确实滚出」—— 计划宽 ≤ 容器宽时旧判据不可见(ModelCatalogPage
        // 未登记锚曾零成本溜过;摘锚与登记各归其位)。
        if (geo.wideAnchors > 0 && !tableScrollDebtApplies(route)) {
          failures.push(`[xviii] ${route} @${vp.width}: 表体自滚锚(data-wide-scroll)未登记(${geo.wideAnchors} 处)—— 补进 TABLE_SCROLL_DEBT 或去掉 wide-scroll`)
        }
        // [x] 要求⑧⑨:卡片档每一格「标签左、值右」,操作格归位行首右上
        stackedInkChecks += geo.stackedInkChecked
        sheetChecks += geo.sheetChecked
        // [xvii] CAESIUM D2(要求②):活跃度一体 + 月份刻度不被裁
        if (geo.sheetCount > 0) {
          failures.push(`[xvii] ${route} @${vp.width}: 活跃度板块非一体或月份被裁(${geo.sheetCount}):${geo.sheet.join('; ')}`)
        }
        if (geo.stackedLeftCount > 0) {
          failures.push(`[x] ${route} @${vp.width}: ${geo.stackedLeftCount} 格值未左贴(要求⑧):${geo.stackedLeft.join('; ')}`)
        }
        if (geo.actionLowCount > 0) {
          failures.push(`[x] ${route} @${vp.width}: 操作列未归位右上(要求⑨):${geo.actionLow.join('; ')}`)
        }
        // [xii] CHROMA D1(要求①):卡片档控件不得被值轨拉长
        controlChecks += geo.controlsChecked
        cardTables += geo.stackedTables
        if (geo.stretchedCount > 0) {
          failures.push(`[xii] ${route} @${vp.width}: ${geo.stretchedCount} 枚控件被拉长(要求①):${geo.stretched.join('; ')}`)
        }
        // [xviii] NEPTUNIUM_V1 D4b/D4c(令⑤):含 KvRow 的格**去整格豁免** ——
        // 每枚 kv-row 的键必须左贴格内容左缘、值必须右贴格内容右缘,多枚必须纵向独占整行。
        kvRowChecks += geo.kvRowChecked
        if (geo.kvIssuesCount > 0) {
          failures.push(`[xviii] ${route} @${vp.width}: ${geo.kvIssuesCount} 处键值行不合「键左值右/独占整行」(令⑤):${geo.kvIssues.join('; ')}`)
        }
        // [xiv] CHROMA D3(要求③):宽档 KvRow 值轨文本左贴
        kvChecks += geo.kvValueChecked
        if (geo.valueRightCount > 0) {
          failures.push(`[xiv] ${route} @${vp.width}: ${geo.valueRightCount} 处表格内容未左贴(要求③):${geo.valueRight.join('; ')}`)
        }
        // [xiii] CHROMA D2(要求②):末列墨迹必须吃到容器右缘(右侧空白带 = 0)
        bandChecks += geo.bandChecked
        if (geo.rightBandCount > 0) {
          failures.push(`[xiii] ${route} @${vp.width}: ${geo.rightBandCount} 张表右侧留空白带(要求②):${geo.rightBand.join('; ')}`)
        }
        // [xix] FERRUM_V1 D1(令①):相邻内容墨距区间(INV-FR-01 ③;末列尾带除外)
        gapChecks += geo.gapChecked
        if (geo.contentGapCount > 0) {
          failures.push(`[xix] ${route} @${vp.width}: ${geo.contentGapCount} 处相邻内容墨距越界(令①「间距合理」):${geo.contentGap.join('; ')}`)
        }
        // [xi] 要求⑪:桌面主力视口必须是**真表**,不得整站落卡片档
        // (根因是「堆叠断点 = 预算」同值 896,而 1280 视口的 Card 内表容器恰 896px)
        if (vp.width >= 1280 && DESKTOP_TABLE_ROUTES.some(r => route === r || route.startsWith(`${r}?`))) {
          if (geo.stackedTables > 0 && geo.rowCount > 0) {
            failures.push(`[xi] ${route} @${vp.width}: ${geo.stackedTables} 张主表落入卡片档(桌面应为真表)`)
          }
        }
      }
      // 自证下限**随实际档位**,不随视口号:卡片档只由**容器宽 < 736** 决定。
      // 手机档(≤390)几乎每表都堆叠 ⇒ 下限 20 枚才有意义;768 视口只有零星卡片档表
      // (实测 19 枚)⇒ 同一天花板会把「本视口卡片档表少」误判成「扫描面空转」。
      // ⇒ 宽视口只要求「量到 ≥1 枚」(非空转),手机档保留强下限。
      // [xvii] 自证:必须真量到过枚月份刻度(0 = 采集面空转,热力图未渲染也算假绿)
      if (vp.width <= 390) {
        expect(sheetChecks, '[xvii] 自证:月份刻度判据必须量到 ≥1 枚(0 = 扫描面空转)').toBeGreaterThanOrEqual(1)
      }
      if (cardTables > 0) {
        expect(controlChecks, `[xii] 自证:卡片档控件宽度判据必须量到 ≥${vp.width <= 390 ? 20 : 1} 枚控件(0 = 扫描面空转)`)
          .toBeGreaterThanOrEqual(vp.width <= 390 ? 20 : 1)
        // CAESIUM D3(要求③/V48):改量墨之后必须有「确实量到格」的下限,
        // 否则「Range 返回 null ⇒ 无判据」会让整条臂重新退化为恒真。
        expect(stackedInkChecks, '[x] 自证:卡片档值右贴判据必须量到 ≥1 格墨迹(0 = 扫描面空转)')
          .toBeGreaterThanOrEqual(1)
      }
      if (vp.width >= 1280) {
        expect(kvChecks, '[xiv] 自证:宽档 KvRow 左贴判据必须量到 ≥1 处(0 = 扫描面空转)').toBeGreaterThanOrEqual(1)
        // [xviii] NEPTUNIUM_V1 D4b:去整格豁免后,KvRow 判据在本视口必须**有落点**
        // ——「卡档判据 ∨ 宽档判据」≥1 都算数:同一枚 KvRow 只有一张尺
        // (卡片档量「键左贴/值右贴/独占整行」,宽档量「值左贴」),按档位择一即覆盖。
        // 旧写法把卡档下限挂在 `vp.width >= 1280` 腿 ⇒ 宽档视口本就几乎没有卡片档表,
        // 该下限恒红(实测 1024/1280 两档红)——**判据挂错了腿**,不是产品缺陷。
        expect(kvRowChecks + kvChecks, '[xviii] 自证:KvRow 判据在本视口必须有落点(卡档或宽档;0 = 该视口没量到 KvRow 格)')
          .toBeGreaterThanOrEqual(1)
        expect(bandChecks, '[xiii] 自证:宽档末列右缘判据必须量到 ≥1 张表(0 = 扫描面空转)').toBeGreaterThanOrEqual(1)
        // [xix] FERRUM_V1 D1 自证:相邻内容墨距判据必须真量到 ≥1 对(0 = 扫描面空转)
        expect(gapChecks, '[xix] 自证:相邻内容墨距判据必须量到 ≥1 对(0 = 扫描面空转)').toBeGreaterThanOrEqual(1)
      }
      // [xviii] 覆盖率自证:**手机档**必须真判到过卡片档 KvRow 格 —— 令⑤ 是**移动端**要求
      // (「所有的列表在移动端视图下…键置左、值置右」),故落点要求在手机视口成立即可。
      // 桌面档(≥1024)内容容器已 ≥736 ⇒ 该档本就以真表为主、KvRow 走宽档那根尺
      // (上面的「卡档 ∨ 宽档 ≥1」已覆盖),把手机下限挂到桌面腿会恒红(实测 1024/1280 两档)。
      if (vp.width <= 390) {
        expect(kvRowChecks, '[xviii] 自证:手机档必须判到 ≥1 枚卡片档 KvRow 格(0 = 又整格豁免了)')
          .toBeGreaterThanOrEqual(1)
      }
      expect(failures, `\n${failures.join('\n')}`).toEqual([])
    })

    // (vi) 业主点名页:UsersPage 全部列在 375/768/1024 下无需横滚即可见
    if (vp.width >= 375) {
      test(`UsersPage 全列零横滚(${vp.width})`, async ({ page }) => {
        test.setTimeout(60_000)
        await gotoApp(page, '/console/users')
        await page.waitForLoadState('load')
        await page.waitForTimeout(600)
        const geo = await scanTableGeometry(page)
        expect(geo.rowCount, 'UsersPage 应至少有种子用户行可测').toBeGreaterThan(0)
        expect(geo.tableScrolling, `UsersPage 表容器不应需要横滚;实测 ${JSON.stringify(geo.tableScrolling)}`).toEqual([])
        expect(geo.intersectCount, `UsersPage 单元格重叠:${geo.intersect.join('; ')}`).toBe(0)
        expect(geo.overflowCount, `UsersPage 单元格溢出:${geo.overflow.join('; ')}`).toBe(0)
      })
    }

    // (viii) 要求⑨:设置页分区导航条零内横滚 + 全部 Tab 名**真可见**
    //      PROMETHIUM_V1 D3(业主第五十五次令⑦改判):Tab 只用于同页面 —— 第三方平台/
    //      邮件两枚路由跳转型 Trigger 退役(一级入口 = 侧栏,NK-02c)⇒ Tab 数 =
    //      分区数(CERIUM D4 的 8 随之改判)。
    //      UNBIHEXIUM_V1 D3(业主令③):mail 分区退役(迁邮件中心 policy 页签)
    //      ⇒ 五分区。WO-164 令⑨重排七分区(site/auth/api/inference/billing/data/legal)
    //      ⇒ 七分区 = 恒 7。
    //      OSMIUM_V1 D9 重写:旧臂只比左右越界 + `scrollWidth-clientWidth`,而换行后的
    //      flex-wrap 盒天然零横滚、第二行也在盒的左右范围内 ⇒ 三条判据同时空转,
    //      业主所见的「只剩三个」(被固定 36px 盒裁掉 + 后一张不透明 Card 盖住)照不出来。
    //      现补**纵向包含**与**遮挡探针**两臂(§9-D 纪律:判据必须能失败)。
    test(`设置页分区条:零内横滚 + 七分区全可见(含纵向与遮挡)+ 条内零菜单件(${vp.width})`, async ({ page }) => {
      test.setTimeout(60_000)
      await gotoApp(page, '/console/settings/site')
      await page.waitForLoadState('load')
      await page.waitForTimeout(400)
      const strip = await page.evaluate(() => {
        const list = document.querySelector('[role="tablist"]') as HTMLElement | null
        if (!list) return null
        const box = list.getBoundingClientRect()
        const tabs = [...list.querySelectorAll<HTMLElement>('[role="tab"]')]
        const probe = tabs.map((el, i) => {
          const r = el.getBoundingClientRect()
          const cx = r.left + r.width / 2
          const cy = r.top + r.height / 2
          const hit = document.elementFromPoint(cx, cy)
          return {
            i,
            text: (el.textContent ?? '').trim(),
            r,
            // 遮挡判据:中心点命中的必须是本 tab 或其后代(否则被后一张卡/别的东西盖住)
            occluded: hit === null || !(hit === el || el.contains(hit) || hit.closest('[role="tab"]') === el),
            inViewport: r.top >= 0 && r.bottom <= innerHeight && r.width > 0 && r.height > 0,
          }
        })
        return {
          overflow: list.scrollWidth - list.clientWidth,
          count: tabs.length,
          listHeight: box.height,
          clipped: probe
            .filter(p => p.r.right > box.right + 1 || p.r.left < box.left - 1 || p.r.width === 0
              || p.r.bottom > box.bottom + 1 || p.r.top < box.top - 1)
            .map(p => `#${p.i} "${p.text}"`),
          occluded: probe.filter(p => p.occluded).map(p => `#${p.i} "${p.text}"`),
          outOfViewport: probe.filter(p => !p.inViewport).map(p => `#${p.i} "${p.text}"`),
          rows: new Set(probe.map(p => Math.round(p.r.top))).size,
          labels: tabs.map(el => (el.textContent ?? '').trim()),
          junkRight: list.querySelectorAll('[data-slot="dropdown-menu-trigger"],[aria-haspopup="menu"]').length,
        }
      })
      expect(strip, '设置页必须存在分区导航条').not.toBeNull()
      expect(strip!.overflow, `分区条自身横向滚动 +${strip!.overflow}px`).toBe(0)
      expect(strip!.count, `Tab 数应恒为七(七分区;WO-164 令⑨);实测标签 ${JSON.stringify(strip!.labels)}`).toBe(7)
      expect(strip!.clipped, `被裁切/超出导航条的分区名:${strip!.clipped.join('; ')}`).toEqual([])
      expect(strip!.occluded, `被遮挡的分区名:${strip!.occluded.join('; ')}`).toEqual([])
      expect(strip!.outOfViewport, `不在视口内的分区名:${strip!.outOfViewport.join('; ')}`).toEqual([])
      // 遮挡探针的**可失败性正控**:窄档必须真出现多行(单行 = 探针没机会区分纵向越界),
      // 视口 360/375/390 下八枚 Tab 名不可能一行排满(实测合计宽 ≈700px)。
      if (vp.width <= 420) {
        expect(strip!.rows, `窄档应换行(实测条高 ${strip!.listHeight}px、行数 ${strip!.rows})`).toBeGreaterThan(1)
      }
      expect(strip!.junkRight, '导航条内不得出现菜单触发件(业主点名的「三个点」)').toBe(0)
      for (const label of strip!.labels) {
        expect(label.length, '分区名不得为空串(空 = 取词失败)').toBeGreaterThan(0)
      }
    })
  })
}

/**
 * NIOBIUM_V1 D4/V121+V122(第二十二次后令④「折叠展开动画导致主界面横向滚动条出现与消失」)。
 *
 * 静态判据([i]/[ii]/[iii])看不见这条:业主报的是**过渡期间**的几何,而过渡只在 200ms 内存在
 * ⇒ 单次稳态快照结构上抓不到(本仓「代码改了门禁还绿」的第五形态:判据从未建过)。
 * 现按帧采样 `#app-scroll` 与全部表体:动画全程横滚量必须恒为 0。
 *
 * 三条在册的可失败性设计:
 *  ① **自证在动画中取样** —— 采样窗口内**让位 gap** 宽必须至少出现两个不同值,
 *     否则判据退化成「又取了一次稳态」;(首跑用 sidebar-container 自证 ⇒ 恒假:
 *     offcanvas 档它只是被平移,宽度恒 288 —— 测量失真不是产品缺陷,已改观测对象)
 *  ② 表体逐枚参与判定(不是 `closest('[data-hscroll]')` 整片豁免,旧版教训);
 *  ③ `data-hscroll` 的**已登记**内容件(趋势图/热力图)不纳入 —— 它们的窄档自滚
 *     是 LUMEN D1 Q1 业主拍板形态,不是本令对象(把它判红会逼人关掉正确形态)。
 */
const ANIM_VIEWPORTS = [1024, 1120, 1200, 1280]
// FERRUM_V1 D11:末位 `/console/commerce/plans` 随订阅域物理退役 ⇒ 改锚在役兑换码台账
// (折叠动画判据与具体页无关,吃的是侧栏让位 gap + 表体横滚两条几何)。
// UNTRITRIUM 批3 C1(WO-131 T2 令②):全局用量页 Tab 化 ⇒ 表体横滚观测改锚 logs 档
// (表体随载体入非缺省 Tab;深链 `?view=logs` 直达,比点击稳)。
const ANIM_ROUTES = ['/console/users', '/console/usage?view=logs', '/usage', '/billing', '/keys', '/console/commerce/redeem-codes']
type AnimFrame = { rail: number, host: number, tables: number }

test('折叠动画全程逐帧零横滚(NIOBIUM D4/V121;静态快照抓不到瞬态)', async ({ page }) => {
  test.setTimeout(240_000)
  for (const width of ANIM_VIEWPORTS) {
    await page.setViewportSize({ width, height: 900 })
    for (const route of ANIM_ROUTES) {
      await gotoApp(page, route)
      await page.waitForLoadState('load')
      await page.waitForTimeout(300)
      const r = await page.evaluate(async () => {
        const frames: Array<{ rail: number, host: number, tables: number }> = []
        // 观测量 = **在流的让位 gap**(288→0/48 逐帧变),不是 sidebar-container:
        // 后者在 offcanvas 收起档只是被平移出屏,自身宽度恒 288 ⇒ 拿它当「在动画中」的
        // 自证会恒假(本臂首跑即以此红,属测量失真而非产品缺陷)。
        const rail = document.querySelector('[data-slot="sidebar-gap"]')
        const trigger = document.querySelector('[data-sidebar="trigger"]')
        if (!rail || !trigger) return { err: '侧栏轨道或折叠钮缺位(判据失去对象)' } as const
        // 采样窗定征化(归因 = 测量失真,非放宽判据):CPU 饥饿下 rAF 掉帧,固定 700ms
        // 窗口偶采不满 8 帧(「采样帧数 7<8」= 判据对象没被采到,而非产品横滚)⇒ 改**计数
        // 驱动**:最少 700ms 且帧数 ≥12 且轨道已观察到 ≥2 个不同宽(过渡确被采到)才收窗,
        // 上限 5s(真不可测环境仍红,阈值零放宽)。产品判据一字未动:全部被采帧的
        // host/表体横滚必须恒 0,稳态空转自检(rails.size>1)保留。
        const stopAt = performance.now() + 700
        const hardCap = performance.now() + 5000
        const distinctRails = new Set<number>()
        trigger.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }))
        await new Promise<void>(res => {
          const tick = () => {
            const host = document.getElementById('app-scroll')!
            // EUROPIUM_V1 D6:请求台账的独立横滚宿主(`wide-scroll` 登记例外)不纳入本臂 ——
            // 它的横滚是**常量**(表宽下限恒定),不随侧栏折叠动画跳变;未登记的
            // 表体自滚由矩阵臂 [xviii] 独立守(本处只排除结构锚,不排除整片)。
            const tables = [...document.querySelectorAll('[data-slot="table-container"]')]
              .filter(t => !t.closest('[data-wide-scroll]'))
              .reduce((m, t) => Math.max(m, t.scrollWidth - t.clientWidth), 0)
            const railW = Math.round(rail.getBoundingClientRect().width)
            distinctRails.add(railW)
            frames.push({
              rail: railW,
              host: host.scrollWidth - host.clientWidth,
              tables,
            })
            const settled = performance.now() >= stopAt && frames.length >= 12 && distinctRails.size >= 2
            if (settled || performance.now() >= hardCap) res()
            else requestAnimationFrame(tick)
          }
          requestAnimationFrame(tick)
        })
        return { frames } as const
      })
      expect((r as { err?: string }).err, `${route} @${width}`).toBeUndefined()
      const frames = (r as { frames: AnimFrame[] }).frames
      expect(frames.length, `${route} @${width}: 采样帧数`).toBeGreaterThanOrEqual(8)
      const rails = new Set(frames.map(f => f.rail))
      expect(rails.size, `${route} @${width}: 采样窗口内侧栏轨道宽度从未变化 = 抓的是稳态,判据空转`).toBeGreaterThan(1)
      const worst = frames.reduce((a, f) => Math.max(a, f.host, f.tables), 0)
      expect(worst, `${route} @${width}: 折叠动画期最大横滚 ${worst}px(host 或表体)`).toBe(0)
    }
  }
})

/**
 * NIOBIUM_V1 D6/V122 —— 纵轴溢出闸(第二十二次后令①「URL 在移动端溢出」的类判据)。
 *
 * 为什么必须新立一条:[i] 比 `documentElement`/`main` 的横滚,[ii] 只比 `rect.right` vs
 * 视口,[iii] 比 `scrollWidth ≤ clientWidth` —— **三条全在横轴上**。而业主报的缺陷实测在
 * 纵轴:可换行的长值装进 `h-9` 单行控件盒 ⇒ 墨迹出色框 32px 并被 `Card{overflow:hidden}`
 * 裁掉 8px(首尾行读不到)。横轴判据在这一形上**恒真**(实测 `#app-scroll` 与整页横滚 = 0,
 * 而同一屏墨迹溢出 32px)⇒ 全绿门禁与业主所见并不矛盾,是判据缺一个轴。
 *
 * 判据按**墨迹**不按盒:载体元素的文字墨迹(用 `Range` 取,不用 border box)必须
 *  ① 完整落在其色框(input-group / 卡片框)内,且
 *  ② 不被任何 `overflow:hidden|clip` 祖先裁掉。
 * 命中面 = 全站(值 + 复制 / 密钥 / 长 URL 的载体都在 input-group 一类里);
 * 表体单元格的裁切语义由 V25 的 `TruncatedText` 与 [iii] 管,不在本令对象内。
 */
const INK_VIEWPORTS = [{ width: 375, height: 667 }, { width: 390, height: 844 }]
/** 业主侧真实形态:接入地址是「scheme + 长主机 + 端口」的一整串(种子源是短 origin,
 *  单行就装得下 ⇒ 用它做判据等于没判)。用管理端真接口喂一条生产长度的线路进来。 */
const LONG_LINE = 'https://hermes-router-gw.example-internal-corp:8443'

test('值载体的墨迹不得越出色框,也不得被祖先裁掉(NIOBIUM D6/V122)', async ({ page }) => {
  test.setTimeout(240_000)
  // 用**页面自己**的 access token 登记线路,不再走一次 `adminToken` 登录:
  // 再登录会签出新的 refresh `jti`,存储态里那枚 refresh 便进「重放」分支 ⇒
  // 后续导航被弹回登录页,载体会变成 0 枚而把判据伪装成「全绿」(本臂首跑即此)。
  // POST 走 page.request(与页面 localStorage 不共享),不会干扰页面自身的会话态。
  const api = adminApi(page, await adminToken(page))
  const created = await api.post('/api/v1/admin/ingress-lines', { origin: LONG_LINE })
  expect(created.ok(), `登记长线路失败(${created.status()})⇒ 本判据会退化成空判`).toBe(true)
  const body = await created.json() as { line: { id: number } }
  try {
    for (const vp of INK_VIEWPORTS) {
      await page.setViewportSize(vp)
      for (const route of ['/keys', '/invites']) {
        // 每次自带登录:存储态里的 access 只有 15min,长矩阵跑到后面会走刷新腿,
        // 一旦刷新链断就静默停在 /login ⇒ 载体 0 枚、判据伪装成全绿(本臂首跑实测 seen=0)。
        await loginAs(page, env.users.admin, env.users.adminPassword, route)
        await page.waitForLoadState('load')
        await page.waitForTimeout(350)
        const bad = await page.evaluate(() => {
          const out: string[] = []
          let seen = 0
          for (const group of [...document.querySelectorAll('[data-slot="input-group"]')]) {
            const carrier = group.firstElementChild
            if (!carrier) continue
            const range = document.createRange()
            range.selectNodeContents(carrier)
            const ink = range.getBoundingClientRect()
            const box = group.getBoundingClientRect()
            if (ink.height === 0) continue // 空载体(骨架/无值)不参与判定
            seen += 1
            const spill = Math.max(0, ink.bottom - box.bottom, box.top - ink.top)
            const label = (carrier.textContent ?? '').trim().slice(0, 40)
            if (spill > 1)
              out.push(`墨迹越出色框 ${spill.toFixed(1)}px(盒 ${Math.round(box.height)} / 墨 ${Math.round(ink.height)})「${label}」`)
            let el = group.parentElement
            while (el && el !== document.body) {
              const ov = getComputedStyle(el).overflowY
              // 纵向滚容器**不是**裁切者:越出它下缘的内容滚得到(V50 的唯一纵滚宿主
              // `#app-scroll` 就在这一层)⇒ 走到这里就停,否则本判据会把「页面要滚动」
              // 误报成「内容被裁」(首轮即以此误报 sidebar-wrapper 的 h-svh overflow-hidden)。
              if (ov === 'auto' || ov === 'scroll') break
              if (ov === 'hidden' || ov === 'clip') {
                const cut = Math.max(0, ink.bottom - el.getBoundingClientRect().bottom)
                if (cut > 1) { out.push(`墨迹被 ${el.tagName.toLowerCase()}[data-slot=${el.getAttribute('data-slot') ?? '-'}] 裁掉 ${cut.toFixed(1)}px「${label}」`); break }
              }
              el = el.parentElement
            }
          }
          return { out, seen }
        })
        expect(bad.out, `${route} @${vp.width}px 墨迹越界清单`).toEqual([])
        if (route === '/keys')
          expect(bad.seen, `/keys 必须真有值载体(${vp.width}px;0 = 判据在该页空转)`).toBeGreaterThanOrEqual(1)
      }
    }
  }
  finally {
    await api.delete(`/api/v1/admin/ingress-lines/${body.line.id}`)
  }
})

/**
 * NIOBIUM_V1 D5/V123 —— 覆盖矩阵由路由表派生对账(第二十二次后令⑤「检查所有页面适配」)。
 *
 * 病灶不是「某一页没调好」,而是**清单靠人记**:`appRoutes()` 与 `router/index.ts` 是两份
 * 事实,漂移方向永远是「新页加在路由表,矩阵不知道」。实测漂移量 = 7 条接入路由
 * (`/invites`、`/console/invite-relations`、`/console/ingress-lines`、`/console/mail/*` 四分区、
 * `/console/providers/new/:vendor`、`/console/usage/user/:userId`)+ 全部匿名面 ——
 * 于是 R1 报的那一页(`/invites` 的链接行)从未被任何几何/重复文本/a11y 闸加载过。
 *
 * 三条防空转断言:①派生集非空且有下限(正则写错 ⇒ 派生 0 条也会「全绿」);
 * ②在册豁免必须**真在路由表里**(防豁免腐化成垃圾抽屉);③每条豁免必须带理由。
 */
test('路由面覆盖矩阵自证:新增一页必须进矩阵或显式登记(NIOBIUM D5/V123)', () => {
  const patterns = routerSurfacePatterns()
  expect(patterns.length, '派生到的独立 UI 面数(骤降 = 解析式与路由记录形态脱节)').toBeGreaterThanOrEqual(30)
  const covered = routes()
  const exempt = REGISTERED_UNCOVERED.map(e => e.pattern)
  const missing = patterns.filter(p =>
    !covered.some(c => patternToRe(p).test(c.split('?')[0]))
    && !exempt.some(e => patternToRe(e).test(p) || patternToRe(p).test(e)))
  expect(missing, `路由表里有、矩阵与豁免都没有的页面:${missing.join(', ')}`).toEqual([])

  // 豁免腐化核:每条登记必须对得上一条真实路由,且写明归属/理由
  for (const e of REGISTERED_UNCOVERED) {
    const hit = patterns.some(p => p === e.pattern || patternToRe(e.pattern).test(p) || patternToRe(p).test(e.pattern))
    expect(hit, `在册豁免 ${e.pattern} 已不在路由表内(死行,应删)`).toBe(true)
    expect(e.reason.length, `${e.pattern} 的豁免必须写理由(≥8 字)`).toBeGreaterThan(8)
  }
  // 扫描器自证:派生集里必须真出现两条已知形态(一条静态、一条带参),否则正则空转
  // RUBIDIUM_V1 D1:邀请关系台账迁 /console/users/invites(扫描自证锚随迁)
  // BROMINE_V1 D8：invites 已改为 `/console/users?view=invites`，自证锚随载体改指。
  expect(patterns).toContain('/console/users')
  expect(patterns.some(p => p.includes(':id'))).toBe(true)
})

/** 登记自证:CONTENT_SCROLL_DEBT 里的路由必须真的在册(防登记腐化)。 */
test('非表格横滚登记条目均指向在册路由(债务登记不腐化)', () => {
  const all = routes()
  for (const d of CONTENT_SCROLL_DEBT) {
    // 参数化路由(`:id` 档)按同一把尺核 —— 登记面与匹配面必须共用 `debtApplies`,
    // 否则「登记了却对不上任何在册路由」的死行可以蒙过字面 toContain。
    const hit = all.some(r => debtApplies(r))
    expect(hit, `登记的 ${d.route} 已不在 m01 路由清单内(死行)`).toBe(true)
    expect(d.reason.length, `${d.route} 的横滚债务必须写明理由`).toBeGreaterThan(8)
  }
})

/** 登录态辅助在窄视口下的可用性由 loginAs 保证(原「反向断言必须能横滚」删除)。 */
test('alice 种子账单数据在位(供 (v) 债务核实用)', async ({ page }) => {
  await loginAs(page, 'alice', 'User#12345', '/billing')
  await page.waitForLoadState('load')
  await page.waitForTimeout(600)
  await expect(page.locator('table tbody tr').first()).toBeVisible()
})
