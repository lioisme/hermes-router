import { expect, test, type Page } from '@playwright/test'
import { loginAs, switchLang } from '../fixtures/helpers'

/**
 * HORIZON D13 / REQ-08 建立,OBSIDIAN_V1 D1 改写,EUROPIUM_V1 D1/D2/D3/D4/D5 改写,
 * **TERBIUM_V1 D1(第六十三次业主令①③⑤⑥)改写**,**HOLMIUM_V1 D7/D10/D4/D3
 * (第六十五次业主令③⑦⑩④)再改写**。
 *
 * 账单明细列契约 + 悬停展开 + 行首成败竖线 + 模型列粘性 + 行值居中。**第六十五次
 * 改判**:十列闭集序 = 模型(置首 + 宽档 sticky,令⑦)→ 思考强度 → 端点 → IP →
 * 计价模式 → Token → 费用 → 延迟 → Key → 时间(Key 悬于延迟与时间之间,令⑦;
 * 表头「推理强度」→「思考强度」,令⑨ termine 收口);Token 行 1 输入 =
 * **未命中缓存的输入**(令①)+ 正上下箭头(令②);延迟行 1 前置「首字」标签 +
 * **双段竖线**;行首 = **成败单色竖线**(非完整指标,令④,绿=成功/红=失败)。
 * **第六十八次 YTTERBIUM_V1 D8(业主令⑧)再改判**:行值由 ERBIUM 令① 的「一律
 * 左对齐」翻为**重力居中**(度量/时间/状态档;长文本截断档登记豁免,模型列仍左贴)。
 * 该表为稠密台账 ⇒ 独立横滚(`min-w`),列契约仍逐列可读。
 *
 * **FERRUM_V1 D8(第八十次业主令⑨⑫;ADR-FR-07)再改判**:账单支持**方向维**
 * (消费模型/生产模型,一份账单两向)——模型列之后新增「方向」列 ⇒ 十一列闭集;
 * 列位后移一位(Token 6 / 费用 7 / 延迟 8 / Key 9 / 时间 10)。
 *
 * **ZINC_V1 D2/D3(第八十一次业主令②③;ADR-ZN-02;R-ZN-01/02)再改判**:
 *  * 「方向」列与文本徽标**退役** —— 方向是**行属性**(1 bit),由行首
 *    已退役的方向件承载(方向只作行属性/筛选)⇒ 回到**十列闭集**,
 *    列位前移一位(Token 5 / 费用 6 / 延迟 7 / Key 8 / 时间 9);
 *  * 表头「思考强度」→「**推理强度**」(令③;词面单源 = `metrics.reasoningEffort`);
 *  * 墨距区间上界由 `16 + ε + 64 = 82`(δ 均摊)塌到 `16 + (ε + 取整) = 19`
 *    (ADR-ZN-01:中间列零富余)。
 */

// ZINC_V1 D2/D3（第八十一次业主令②③；ADR-ZN-02；R-ZN-01/02）：
//  * 「方向」列**退役**（方向 = 行属性 `data-direction`）⇒ 回到十列；
//  * 「思考强度」→「推理强度」（令③；词面单源 = `metrics.reasoningEffort`）。
// DUBNIUM_V1 D6(第一百零二次业主令⑥)改判:列序 = 模型/用户(Key)/计价模式/Token/
// 费用/延迟/推理强度/端点/IP/时间(十列闭集不变,仅重排);行首成败竖线
// (StatusBarCell)整件退役 —— 成败 = 失败行整行红底(透明 8% 档)+ 成功行零装饰。
const EXPECTED_COLUMNS = [
  '模型',
  '状态',
  '用户',
  '计价模式',
  'Token',
  '费用',
  '延迟',
  '推理强度',
  '端点',
  'IP',
  '时间',
] as const

/**
 * 被合流的拆分列名 + 已退役列,任何情况下不得再作为独立表头出现。
 *
 * ZINC_V1 D2/D3 新增两枚禁词:
 *  * `方向` —— 列已退役（令②「移除「方向」指标与徽标文本」；方向是行属性）；
 *  * `思考强度` —— 词面已改判为「推理强度」（令③）。
 */
// 「用户」原在禁列(ZINC 时代个人账单只标 Key);第一百一十九次业主令⑧改判
// 「账单调用记录与全局用量一模一样」⇒ 用户列(用户名/Key 双行)回位,禁列随之收缩。
const FORBIDDEN_HEADERS = ['输入', '输出', '缓存', '首Token', 'Token 全部', '类型', '流式', '调入', '调出', '方向', '思考强度'] as const

/**
 * 列位(0 基;表头序 ⇄ 表体序逐列等位,令⑦)。
 * **DUBNIUM_V1 D6(第一百零二次业主令⑥)列序重排**:模型 / 用户·Key / 计价模式 /
 * Token / 费用 / 延迟 / 推理强度 / 端点 / IP / 时间。
 * **BARIUM_V1 D4(第一百零九次业主令 TG09)**:模型(0) 与用户·Key(2) 之间插入
 * 「状态」徽标列(1)——状态用徽标(码+文案)表达,禁行背景色补语义(TERMS §25)
 * ⇒ 十一列闭集。
 * **UNTRITRIUM 批3R(追加令②/Q7)**:「端点 + 出站端点」合并单列双行 = 入站/出站
 * 路径真值 ⇒ **十一列闭集**(IP 9 / 时间 10;base_url 商业机密退役)。
 */
const COL = {
  model: 0,
  status: 1,
  key: 2,
  tokens: 4,
  cost: 5,
  latency: 6,
  reasoning: 7,
  // 批3R(Q7):出站端点列退役并双行合入「端点」⇒ IP 8 / 时间 9…10 顺移(十一列)。
  time: 10,
} as const

/** ZINC_V1 D1:相邻内容墨距区间单源 = 后端标准（`colWidth.ts` 的两枚常量同值）。 */
const GAP_MIN_PX = 16

test.describe('j19 账单列契约(第六十五次令⑦⑩④;ZINC_V1 D2 起十列)', () => {
  /**
   * 列序读取必须**双形态同判**:宽档是表头行,窄档(堆叠)表头按设计隐藏,
   * 列名改由 `td[data-col-label]` 承载 —— 而那份标签的唯一来源就是表头(`Table.vue` 同步),
   * 故两种读法都必须等于同一份 10 列契约,否则就是「堆叠档洗掉了列契约」。
   */
  async function columnLabels(page: Page): Promise<string[]> {
    const header = page.locator('table thead').first()
    await expect(header, '账单页必须存在表头节点(隐藏不等于删除)').toHaveCount(1)
    if (await header.isVisible()) {
      return (await header.locator('th').allTextContents()).map(h => h.trim()).filter(Boolean)
    }
    return page.evaluate(() => {
      const row = document.querySelector('tbody tr')
      if (!row) return []
      return [...row.children]
        .map(td => (td as HTMLElement).dataset.colLabel ?? '')
        .filter(Boolean)
    })
  }

  test('11 列齐备且顺序 = 令⑦闭集(ZINC D2 方向列退役;UNTRITRIUM 批3R/Q7 端点单列双行),禁拆分列与退役词回潮', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    const heads = await columnLabels(page)
    expect(heads, `账单列契约应为 11 列;实际:${JSON.stringify(heads)}`).toEqual([...EXPECTED_COLUMNS])
    for (const banned of FORBIDDEN_HEADERS) {
      expect(heads, `退役列「${banned}」不得再独立成列`).not.toContain(banned)
    }
  })

  test('用户列 = 用户名/Key 双行(119次令⑧:与全局用量一模一样;格内零标签)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    // 行序随他户调用变化(并行旅程/种子多户)⇒ 按内容锁定 alice 的行,不假设首行。
    const row = page.locator('table tbody tr').filter({ hasText: 'alice' }).first()
    await expect(row, '账单必须有 alice 的行').toBeVisible()
    const cell = row.locator('td').nth(COL.key)
    const text = (await cell.textContent())?.trim() ?? ''
    // 令③(56 次改判)沿用:格内零「Key 名称」/「用户名」前置标签(UserKeyCell 直写值)
    expect(text, `用户列不得含「Key 名称」标签:${text}`).not.toContain('Key 名称')
    expect(text, `用户列不得含「用户名」标签:${text}`).not.toContain('用户名')
    // 119次令⑧改判:账单调用记录与全局用量一模一样 ⇒ 用户列 = 用户名上/Key 名下双行
    expect(text, `用户列应含用户名:${text}`).toContain('alice')
  })

  test('Token 列悬停展开四指标明细,标签 = 全部/输入/输出/缓存(要求②)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    // 两向同表：生产行走「应收/实收」金额对 ⇒ 取**消费行**（不依赖行序；
    // j36 等旅程会为本用户新增生产行，首行可能因此换向）。
    const consumed = page.locator('table tbody tr[data-direction="consumed"]').first()
    const tokenCell = consumed.locator('td').nth(COL.tokens)
    await expect(tokenCell).toBeVisible()
    // 15D D15 契约:浮层只由**右侧独立信息图标**触发(悬停数字本身不弹)⇒ 瞄准触发器
    await tokenCell.locator('[data-slot="tooltip-trigger"]').hover()
    const tip = page.locator('[role=tooltip]').first()
    await expect(tip, 'Token 单列必须悬停给出四项明细').toBeVisible({ timeout: 4000 })
    const tipText = ((await tip.textContent()) ?? '').trim()
    for (const label of ['全部', '输入', '输出', '缓存']) {
      expect(tipText, `Token 悬停明细缺「${label}」:${tipText}`).toContain(label)
    }
    // 业主要求②「不要把用户当傻子」:序列名不得再带单位词、算式或括号旁注
    for (const banned of ['Token 全部', '总量', '输入+输出', '缓存命中', '(']) {
      expect(tipText, `Token 明细出现冗余表述「${banned}」:${tipText}`).not.toContain(banned)
    }
  })

  test('Token 行 1 图标 = 正上下箭头(令②):ArrowDown 输入 / ArrowUp 输出,无斜向箭头', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    // 两向同表：生产行走「应收/实收」金额对 ⇒ 取**消费行**（不依赖行序；
    // j36 等旅程会为本用户新增生产行，首行可能因此换向）。
    const consumed = page.locator('table tbody tr[data-direction="consumed"]').first()
    const tokenCell = consumed.locator('td').nth(COL.tokens)
    // 输入/输出/缓存 + 信息图标四枚;输入 ↓ 与输出 ↑ 有显式 testid 锚
    await expect(tokenCell.locator('svg'), 'Token 格应含 4 枚 MorphIcon').toHaveCount(4)
    await expect(tokenCell.locator('[data-testid="token-input-arrow"]'), '输入 = 正下箭头(↓)').toHaveCount(1)
    await expect(tokenCell.locator('[data-testid="token-output-arrow"]'), '输出 = 正上箭头(↑)').toHaveCount(1)
  })

  // 三格双行与延迟双段竖线契约(既有,列位随令⑦平移)
  test('延迟列恒双行 = 首字 + 耗时,双段竖线在位,三名三值进 Tooltip(令②⑤)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    const latencyCell = page.locator('table tbody tr').first().locator('td').nth(COL.latency)
    const text = (await latencyCell.textContent())?.trim() ?? ''
    expect(text, `延迟列应含「首字」标签:${text}`).toContain('首字')
    expect(text, `延迟列应含耗时行标签:${text}`).toContain('耗时')
    const segments = await latencyCell.locator('span[aria-hidden="true"].rounded-full > span').count()
    expect(segments, '延迟单元格应有双段竖线(上段首字色 / 下段耗时色,缺值段不显)').toBeGreaterThanOrEqual(1)
    expect(segments, '双段竖线最多两段').toBeLessThanOrEqual(2)
    await latencyCell.locator('[data-slot="tooltip-trigger"]').hover()
    const tip = page.locator('[role=tooltip]').first()
    await expect(tip, '延迟列悬停必须分别给出延迟与首字口径').toBeVisible({ timeout: 4000 })
    const tipText = (await tip.textContent()) ?? ''
    expect(tipText, `延迟明细应含「延迟」:${tipText}`).toContain('延迟')
    expect(tipText, `延迟明细应含「首字」:${tipText}`).toContain('首字')
    expect(tipText, `延迟明细含机制旁白:${tipText}`).not.toContain('上游调用')
  })

  test('Token / 费用两列恒双行(令②):Token = 输入+输出 / 缓存;费用 = 应付 / 实付', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    // 两向同表：生产行走「应收/实收」金额对 ⇒ 取**消费行**（不依赖行序；
    // j36 等旅程会为本用户新增生产行，首行可能因此换向）。
    const consumed = page.locator('table tbody tr[data-direction="consumed"]').first()
    const tokenCell = consumed.locator('td').nth(COL.tokens)
    const tokenText = (await tokenCell.textContent()) ?? ''
    expect(tokenText, 'Token 列应含 sr-only 输入语义').toContain('输入')
    expect(tokenText, 'Token 列应含 sr-only 输出语义').toContain('输出')
    expect(tokenText, 'Token 列缓存行恒显').toContain('缓存')
    const costCell = consumed.locator('td').nth(COL.cost)
    const costText = (await costCell.textContent()) ?? ''
    expect(costText, '费用列应含「应付」').toContain('应付')
    expect(costText, '费用列应含「实付」(恒双行)').toContain('实付')
  })

  test('时间列居末位(令①)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    const cell = page.locator('table tbody tr').first().locator('td').nth(COL.time)
    const text = (await cell.textContent())?.trim() ?? ''
    expect(text, `末列应为时间戳:${text}`).toMatch(/\d{4}-\d{2}-\d{2}\s\d{2}:\d{2}:\d{2}/)
  })

  test('行成败 = 状态徽标列、行零背景装饰(DUBNIUM D6 竖线退役;BARIUM TG09 红底退役)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    // 行首成败竖线(StatusBarCell)整件退役:全表零枚。
    // BARIUM_V1 D5(TG09):失败行整行红底**退役** —— 状态表达 = 「状态」徽标列
    // (码+五语文案,TERMS §25);成功/失败行统一零装饰(宪审 BA-01b 禁回潮)。
    await expect(page.locator('[data-testid="row-status-bar"]'), '行首成败竖线已退役').toHaveCount(0)
    // 首行可能是任何方向/成败(并行旅程同时落账)⇒ 成败呈现断言锚**种子保证在位
    // 的消费成功行**(seed 恒有 vm-chat 成功调用),不锚「第一行」。
    const successRow = page.locator('table tbody tr[data-direction="consumed"][data-status="success"]').first()
    await expect(successRow, '种子消费成功行必须在账').toBeVisible({ timeout: 10_000 })
    const cls = (await successRow.getAttribute('class')) ?? ''
    expect(cls, `行零装饰(TG09 红底退役,不得挂红底):${cls}`).not.toContain('bg-destructive')
    // 状态徽标列在位(模型与 Key 之间):成功行徽标 = 200 + 五语「成功」词面
    const badge = successRow.locator('[data-testid="call-status-badge"]')
    await expect(badge, '状态徽标在位(TG09)').toBeVisible()
    expect((await badge.textContent())?.trim() ?? '').toContain('200')
    // 表头恒十一列:BARIUM TG09 状态徽标列(模型与 Key 之间)+ UNTRITRIUM 批3R/Q7 端点单列双行
    const heads = await page.locator('table thead th').count()
    expect(heads, '状态徽标列入位(十一列闭集)').toBe(11)
    // IODINE_V1 D3（令②）：模型前不再显示「消费/生产」；方向只作行属性供筛选/详情，
    // 不渲染前置徽标、不占列。
    expect(['consumed', 'produced']).toContain(await successRow.getAttribute('data-direction'))
    await expect(successRow.locator('[data-testid="direction-label"]')).toHaveCount(0)
    const firstCellText = (await successRow.locator('td').first().textContent())?.trim() ?? ''
    expect(firstCellText).not.toMatch(/消费|生产/)
  })

  test('模型列 = 行首 sticky(令⑦):横向滑动后模型表头与单元格仍在视口', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    const modelCell = page.locator('table tbody tr').first().locator('td').nth(COL.model)
    await expect(modelCell).toBeVisible()
    const scroller = page.locator('[data-slot="table-container"]').first()
    const before = await modelCell.boundingBox()
    await scroller.evaluate(el => { el.scrollLeft = 600 })
    await page.waitForTimeout(100)
    const after = await modelCell.boundingBox()
    expect(before?.x ?? -1, '模型列初始应在视口内').toBeGreaterThanOrEqual(0)
    expect(after?.x ?? -1, '横滚 600px 后模型列仍粘在左缘').toBeGreaterThanOrEqual(0)
  })

  /**
   * **YTTERBIUM_V1 D8(第六十八次业主令⑧,2026-10-14)改判**:全列(令后 = 十一列)行值**重力居中**。
   *
   * 令源链:HOLMIUM 令⑩「全部居中」→ ERBIUM 令①「一律左对齐」(摘 COL_CENTER)
   * → **YTTERBIUM 令⑧「前端所有界面表格列表中的值须重力居中」(账单/全局用量的
   * 延迟指标值现非居中被点名)**。
   *
   * **LUTETIUM_V2 D7 改判(第六十九次业主令⑪)**:令⑪ 把「重力居中」明确为
   * **纵向**、横向一律**左对齐** ⇒ 旧断言(计算样式 = center)整体作废;本用例改为
   * 断言:① 横向 ∈ {start, left}(度量/时间/状态各档 + 模型档同律);② 纵向
   * `vertical-align = middle`(令⑪ 的纵向半区,此前**零判据覆盖**)。
   *
   * 判据(结果级):表头与单元格逐列读计算样式 —— 横向左贴、纵向居中;
   * 对齐来源仍是列档 `cls` 单源(表头/单元格同串)⇒ 两档不分叉。
   */
  test('全列行值横向左对齐 + 纵向居中(令⑪):th/td 均 start|left ∧ middle', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    const alignOf = (loc: ReturnType<Page['locator']>) =>
      loc.evaluate(el => getComputedStyle(el).textAlign)
    const vAlignOf = (loc: ReturnType<Page['locator']>) =>
      loc.evaluate(el => getComputedStyle(el).verticalAlign)
    // 度量三格(Token/费用/延迟)+ 时间列 = 旧居中面,今一律左贴
    for (const i of [COL.tokens, COL.cost, COL.latency, COL.time]) {
      const head = await alignOf(page.locator('table thead th').nth(i))
      const cell = await alignOf(page.locator('table tbody tr').first().locator('td').nth(i))
      expect(['start', 'left'], `列 ${i} 表头应左贴(令⑪),实得 ${head}`).toContain(head)
      expect(['start', 'left'], `列 ${i} 单元格应左贴(令⑪),实得 ${cell}`).toContain(cell)
      // 纵向重心:基元 `align-middle`(上游逐字节,禁改)
      const headV = await vAlignOf(page.locator('table thead th').nth(i))
      const cellV = await vAlignOf(page.locator('table tbody tr').first().locator('td').nth(i))
      expect(headV, `列 ${i} 表头应纵向居中(令⑪),实得 ${headV}`).toBe('middle')
      expect(cellV, `列 ${i} 单元格应纵向居中(令⑪),实得 ${cellV}`).toBe('middle')
    }
    // 长文本截断档(模型列)同律左贴 —— 左锚保留是「零截断静默」的前提
    const modelHead = await alignOf(page.locator('table thead th').nth(COL.model))
    expect(['start', 'left'], `模型列左贴(左锚保留),实得 ${modelHead}`).toContain(modelHead)
  })

  test('模型列悬停浮出完整值 Tooltip(截断时才挂)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    const firstBodyRow = page.locator('table tbody tr').first()
    await expect(firstBodyRow).toBeVisible()

    const keyCell = firstBodyRow.locator('td').nth(COL.model)
    await keyCell.hover()
    await page.waitForTimeout(400)
    const tooltip = page.locator('[role=tooltip], [data-state=delayed-open]').first()
    const tooltipVisible = await tooltip.isVisible().catch(() => false)
    const cellScrolls = await keyCell.evaluate((el) => {
      const inner = el.firstElementChild as HTMLElement | null
      return inner ? inner.scrollWidth > inner.clientWidth : false
    })
    if (cellScrolls) {
      expect(tooltipVisible, '单元格被截断时悬停必须出现完整值 Tooltip').toBeTruthy()
    }
  })

  /**
   * **AC-17(YTTERBIUM_V1 D9,业主令⑨)+ POLONIUM_V1 D3(令②)**:五语列宽探针。
   *
   * 病灶与真值:两列原挂 `COL.state`(64px),`TableHead` 基线 `whitespace-nowrap`
   * + `table-fixed` ⇒ pt 长词被静默裁切;初版只收口值侧,列头仍溢出压相邻表头。
   * 判据 = 结果级:①十列表头 `scrollWidth ≤ clientWidth + 1`(零溢出);
   * ②列头**墨宽**(Range 实测,不受 `overflow:hidden` 遮蔽)入内容盒。
   * POLONIUM D3 把探针面由四列扩到全列;ZINC_V1 D2 后 = **十列**(方向列退役),
   * 并把判据由「滚动宽」升级为「墨宽」——
   * 后者才是「列宽 ≥ 列头墨宽」的直接判据(CW-04 的过疏侧由静态 `column_slack.mjs` 守)。
   * UNTRITRIUM 批3R(Q7):十二列 → 十一列(端点单列双行;出站端点词面退役)。
   */
  test('五语列宽:十一列表头零溢出且墨宽入盒(令②;pt/en 长词真渲染;BARIUM TG09 状态徽标列;UNTRITRIUM 批3R/Q7 端点单列双行)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    for (const lang of ['zh', 'en', 'ja', 'ko', 'pt'] as const) {
      await switchLang(page, lang)
      await expect(page.locator('table thead th').first()).toBeVisible({ timeout: 10_000 })
      const heads = page.locator('table thead th')
      const n = await heads.count()
      // BARIUM_V1 D4(TG09)+ UNTRITRIUM 批3R(Q7):十一列闭集(… / 端点(双行) / IP / 时间)
      expect(n, `[${lang}] 请求台账恒十一列(TG09 状态徽标列+批3R 端点单列双行)`).toBe(11)
      for (let i = 0; i < n; i++) {
        const m = await heads.nth(i).evaluate((el) => {
          const range = document.createRange()
          range.selectNodeContents(el)
          const ink = range.getBoundingClientRect().width
          const cs = getComputedStyle(el)
          const pad = Number.parseFloat(cs.paddingLeft) + Number.parseFloat(cs.paddingRight)
          return { over: el.scrollWidth - el.clientWidth, ink, box: el.clientWidth - pad }
        })
        expect(m.over, `[${lang}] 第 ${i} 列表头溢出 ${m.over}px(档宽不足 ⇒ 文本重叠)`).toBeLessThanOrEqual(1)
        expect(m.ink, `[${lang}] 第 ${i} 列表头墨宽 ${m.ink} > 内容盒 ${m.box}`).toBeLessThanOrEqual(m.box + 1)
      }
    }
  })

  /**
   * **FERRUM_V1 D1 立（第八十次业主令①）→ ZINC_V1 D1 改判（ADR-ZN-01）**:
   * 相邻两列**内容墨距**区间探针。
   *
   * 判据(INV-ZN-01 ③):`gap = 列宽 − 内容需求`,内容需求 = max(表头墨宽, 值墨宽,
   * 内容下界 56px)(无名列不吃下界;该列无表头墨 ⇒ 不成对,跳过)。
   * **BROMINE_V1 D1 改判（令③④；ADR-BR-01）**：data 列均分富余 ⇒ 墨距可 >19；
   * 判据改为「下界 ≥16 ∧ 各 data 列 share 差 ≤3px」——单一吸收列/声明宽=渲染目标
   * 仍落网，而「均分富余」本身不再被误判为间距过大。
   *
   * **v3 → v3.1 的判据反转**:v3 的上界是 `16 + ε + 64 = 82`(δ 随容器漂移);v3.1 把
   * 「中间列吃富余」整条腿退役 ⇒ 上界塌到 `16 + (ε + 取整 1px) = 19`,**与容器宽无关**。
   * 于是本探针在三档容器宽下逐档跑:任何一档 gap 越上界即红 —— 均摊回潮 / 单一吸收列
   * 回潮 / 浏览器按比例摊派,三种形态全部落网（旧 v3 判据在 82px 上界下**看不见** δ 的存在,
   * 这正是 ZN-01 的判据盲区）。
   *
   * 自证锚 = 模型列相邻 data 列反例面(旧「模型→推理强度」;DUBNIUM D6 列序重排后
 * 失邻,BARIUM TG09 起锚改「模型→状态」)+「Token→费用」。
   */
  test('内容墨距下界 + data 列 share 均匀:模型→状态 / 状态→用户 / Token→费用(令③④;DUBNIUM D6 列序;119次令⑧用户列)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    await expect(page.locator('table tbody tr').first()).toBeVisible({ timeout: 10_000 })

    const PAD2 = GAP_MIN_PX  // 2×cellPadding(px-2 ⇒ 8/侧)
    const MIN_CONTENT = 56   // COL_MIN_CONTENT_PX

    const columnGaps = () => page.evaluate(({ minContent }: { minContent: number }) => {
      const inkRightOf = (el: HTMLElement): number => {
        // 可见墨迹:内容盒左缘起的右缘延伸,被内容盒裁切后取 max(与 StackTable 的量法同式,
        // 但这里**不**跳过裁切 —— 探针量的是渲染真相)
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
      const table = document.querySelector('[data-slot="table-container"] table') as HTMLElement | null
      const heads = table ? ([...table.querySelectorAll('thead th')] as HTMLElement[]) : []
      const rows = table ? ([...table.querySelectorAll('tbody tr')] as HTMLElement[]) : []
      if (heads.length < 2 || rows.length === 0) return []
      const inkByCol = heads.map(() => 0)
      for (const tr of rows.slice(0, 40)) {
        ;[...tr.children].forEach((td, i) => {
          const cell = td as HTMLTableCellElement
          if (i >= heads.length || cell.colSpan > 1) return
          inkByCol[i] = Math.max(inkByCol[i] ?? 0, inkRightOf(cell))
        })
      }
      heads.forEach((th, i) => {
        inkByCol[i] = Math.max(inkByCol[i] ?? 0, inkRightOf(th))
      })
      const out: Array<{ pair: string, gap: number, dataCol: boolean }> = []
      // BARIUM_V1 D4(TG09):「状态」徽标列吃 `COL.badge`(flex 有界档,非 data 均分列)
      // ⇒ 其墨距不参与「data 列 share 均匀」判据(否则会把有界 flex 列误判成单一吸收列);
      // 下界判据照常适用。
      // UNTRITRIUM 批3R(Q7):端点(双行) = `boundedSpec` 截断档(典型值墨宽≈上界
      // 176),URL 超上界被封顶 ⇒ gap 由 ink 决定,天然不满足「share 均匀」——
      // 极差判据域随之排除两枚截断档(下界判据照常;零溢出/墨宽入盒另由五语臂守)。
      const NOT_DATA = new Set(['状态', '端点'])
      for (let i = 0; i < heads.length - 1; i++) {
        const label = (heads[i]!.textContent ?? '').trim()
        if (!label) continue // 无名列(勾选/操作)无表头墨 ⇒ 不成对
        const width = heads[i]!.getBoundingClientRect().width
        const judge = Math.max(inkByCol[i] ?? 0, minContent)
        out.push({ pair: `${label}→${(heads[i + 1]!.textContent ?? '').trim()}`, gap: width - judge, dataCol: !NOT_DATA.has(label) })
      }
      return out
    }, { minContent: MIN_CONTENT })

    for (const width of [1440, 1920, 2560]) {
      await page.setViewportSize({ width, height: 900 })
      await page.waitForTimeout(250)
      const gaps = await columnGaps()
      expect(gaps.length, `[${width}] 探针必须有落点(相邻表头对)`).toBeGreaterThanOrEqual(5)
      // 自证:两个反例面必须真在探针里(探针缩水 = 假绿)。DUBNIUM D6 列序重排后,
      // 模型列相邻 data 列 = Key;BARIUM TG09 起模型与 Key 之间插入「状态」徽标列
      // ⇒ 原「模型→Key」邻对改为「状态→Key」,并新增「模型→状态」作徽标列下界锚。
      // 119次令⑧(THORIUM D7 单源上收后两页同构):用户面词面 = 「用户」双行
      // ⇒「状态→Key」改判「状态→用户」(UNTRITRIUM 批3 O-100 j19×3 归因收口)。
      for (const needle of ['模型→状态', '状态→用户', 'Token→费用']) {
        expect(gaps.some(g => g.pair === needle), `[${width}] 探针缺反例面对「${needle}」`).toBe(true)
      }
      for (const { pair, gap } of gaps) {
        expect(gap, `[${width}]「${pair}」内容墨距 ${gap.toFixed(1)}px < 下界 ${PAD2}(挤在一起)`).toBeGreaterThanOrEqual(PAD2 - 1)
      }
      // v4：富余在 data 列间**均分** ⇒ 各 data 列墨距的极差 ≤3px（基宽取整 + 2px ε）。
      // 单一吸收列（旧尾带）会让极差达到数百 px；BARIUM TG09 起「状态」徽标列
      // （badge 档 flex）非 data 列，不参与本判据。
      const gapValues = gaps.filter(g => g.dataCol).map(g => g.gap)
      const spread = Math.max(...gapValues) - Math.min(...gapValues)
      expect(spread, `[${width}] data 列 share 不均（极差 ${spread.toFixed(1)}px ⇒ 单一吸收列回潮）`).toBeLessThanOrEqual(3)
    }
  })

  /**
   * **POLONIUM_V1 D3(令②)改判(FERRUM_V1 D1;ADR-FR-01/02)**:端点/IP 两列的判据
   * 从「声明地板(160/112)」改为「**内容驱动足量**」——
   *  · 旧标准把声明宽当渲染目标(审计 FR-01/02:列宽与内容脱钩,业主点名反例);
   *    声明宽已降格为截断上界 ⇒ 地板断言本身是退役标准的载体。
   *  · 新标准下列宽 = max(表头墨, 本列值墨, 56) + 2×cellPadding + ε（v3.1：无 δ）,
   *    等价且**更强**的判据 = 本列**文本不被裁切**(自然值墨 ≤ 内容盒)且 ≥ 内容下界 56。
   *  · 列位按**表头词面**取(旧形态按序号 2/3 ⇒ FERRUM D8 在模型列后插入「方向」列,
   *    序号整体后移,旧断言量到了「推理强度」—— 判据必须锚词面,不锚序号;
   *    ZINC_V1 D2 方向列退役后序号又前移一位,锚词面的纪律再次被证明是必要的)。
   */
  test('端点 / IP 列内容驱动足量(令②改判):值墨不截断 + ≥ 内容下界', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    await expect(page.locator('table tbody tr').first()).toBeVisible({ timeout: 10_000 })
    const columns = await page.evaluate(() => {
      const table = document.querySelector('[data-slot="table-container"] table') as HTMLElement | null
      if (!table) return []
      const heads = [...table.querySelectorAll('thead th')] as HTMLElement[]
      const rows = [...table.querySelectorAll('tbody tr')] as HTMLElement[]
      /** 自然墨宽(**不**按内容盒裁切):被裁切文本的 Range 仍报完整行宽 ⇒ 截断可判。 */
      const naturalInk = (el: HTMLElement): number => {
        const rect = el.getBoundingClientRect()
        const cs = getComputedStyle(el)
        let right = rect.left + (Number.parseFloat(cs.paddingLeft) || 0)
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
        return right - (rect.left + (Number.parseFloat(cs.paddingLeft) || 0))
      }
      return heads.map((th, i) => {
        const cs = getComputedStyle(th)
        let maxInk = naturalInk(th)
        let lineInks: number[] | undefined
        for (const tr of rows) {
          const td = tr.children[i] as HTMLElement | undefined
          if (td) {
            maxInk = Math.max(maxInk, naturalInk(td))
            // 批3R(Q7):端点列 = 单列双行(入站/出站两个行容器)⇒ 逐行量墨,
            // 入站行(平台协议路径,常量闭集)恒不截断;出站行为无界长串走
            // TruncatedText 截断档(NOT_DATA 同源;完整值经 Tooltip)。
            const lines = td.querySelectorAll<HTMLElement>(':scope > div > span')
            if (lines.length === 2) {
              lineInks = [...lines].map(l => naturalInk(l))
            }
          }
        }
        return {
          label: (th.textContent ?? '').trim(),
          contentBox: th.getBoundingClientRect().width
            - (Number.parseFloat(cs.paddingLeft) || 0)
            - (Number.parseFloat(cs.paddingRight) || 0),
          maxInk,
          thInk: naturalInk(th),
          lineInks,
        }
      })
    })
    for (const label of ['端点', 'IP']) {
      const col = columns.find(c => c.label === label)
      expect(col, `探针缺列「${label}」(词面锚不得漂移)`).toBeTruthy()
      expect(col!.contentBox, `[${label}] 内容盒 ${col!.contentBox.toFixed(1)}px ≥ 内容下界 56`).toBeGreaterThanOrEqual(56)
      // 批3R(Q7):表头墨单独判(令⑨ 表头零截断);数据墨判据分型 ——
      // IP(单行有界)仍全行不截断;端点(双行)判入站行不截断 + 双行容器在位,
      // 出站行(无界长串)走 TruncatedText 截断档(完整值 Tooltip,模型列同款)。
      expect(
        col!.thInk,
        `[${label}] 表头墨 ${col!.thInk.toFixed(1)}px > 内容盒 ${col!.contentBox.toFixed(1)}px(= 表头截断;令⑨)`,
      ).toBeLessThanOrEqual(col!.contentBox + 1)
      if (label === 'IP') {
        expect(
          col!.maxInk,
          `[${label}] 值墨 ${col!.maxInk.toFixed(1)}px > 内容盒 ${col!.contentBox.toFixed(1)}px(= 截断;旧形态 28px 病灶)`,
        ).toBeLessThanOrEqual(col!.contentBox + 1)
      }
      if (label === '端点') {
        expect(col!.lineInks, '[端点] 双行行墨探针必须在位(批3R 单列双行)').toBeTruthy()
        expect(col!.lineInks!.length, '[端点] 恰两行(入站/出站)').toBe(2)
        expect(
          col!.lineInks![0],
          `[端点] 入站行墨 ${col!.lineInks![0].toFixed(1)}px > 内容盒 ${col!.contentBox.toFixed(1)}px(= 截断)`,
        ).toBeLessThanOrEqual(col!.contentBox + 1)
      }
    }
  })
})