import { test, expect } from '@playwright/test'
import { collectConsoleErrors, env, expectNoRefetch, gotoApp, publicConfig } from '../fixtures/helpers'

/**
 * J11 API 密钥(user)。
 * 断言:创建 → 完整密钥回看弹层(密钥详情)→ 关闭;行内启停 Switch 零整表重取;
 * 删除经 destructive 确认(确认钮 =「删除」)。全程零控制台错误。
 */
test.describe('J11 API 密钥生命周期', () => {
  test('创建/回看/启停零重取/删除', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/keys')

    // ① 创建
    await page.getByTestId('keys-create').click()
    await page.locator('#key-name').fill('j11-key')
    await page.getByTestId('keys-create-submit').click()

    // ② 创建后一次性明文弹层(PALLADIUM D1:与行级复制**同一载体**;底钮走稳定钩子,
    //    「关闭」这个名字属于基元自带的 X ⇒ 按名定位会撞 strict mode)
    const reveal = page.getByRole('dialog').filter({ hasText: '密钥已创建' })
    await expect(reveal).toBeVisible()
    await expect(reveal.getByTestId('key-plaintext-value')).toHaveValue(/sk-/)
    await reveal.getByTestId('key-plaintext-close').click()
    await expect(reveal).toBeHidden()

    // ②.1 行内**无**「查看」文本钮;动作收进「更多」图标菜单(WO-120 令⑤),
    // 「查看密钥」= 菜单项(打开同一复制弹层)
    await expect(page.getByTestId('keys-row-reveal')).toHaveCount(0)
    await page.locator('[data-testid^="row-more"]').first().click()
    await page.locator('[data-action="view"]').click()
    const copyDialog = page.getByRole('dialog').filter({ hasText: '复制密钥' })
    await expect(copyDialog).toBeVisible()
    const plain = await copyDialog.getByTestId('key-plaintext-value').inputValue()
    expect(plain.length, '弹层应给出非空明文').toBeGreaterThan(8)
    await copyDialog.getByTestId('key-plaintext-close').click()
    await expect(page.getByRole('dialog').filter({ hasText: '复制密钥' })).toHaveCount(0)
    // 关闭即让明文离开 DOM(V84)。⚠ 不能拿 `sk-` 前缀当判据:掩码轨本就以此开头,
    // 那种断言恒红;只能拿**这一次取到的完整串**做残留断言。
    await expect(page.locator('body'), '关闭后页面不得残留明文密钥').not.toContainText(plain)

    // ③ 行内启停:零整表重取(D1 范式)
    const sw = page.getByRole('switch', { name: 'j11-key' })
    await expect(sw).toBeVisible()
    const guard = expectNoRefetch(page, [/\/v1\/keys/])
    await sw.click()
    await guard.assert()

    // ④ 删除(行级 destructive 确认,确认钮文案 =「删除」;WO-120 令⑤ 菜单项)
    const row = page.locator('tr', { has: sw })
    await row.locator('[data-testid^="row-more"]').click()
    await page.locator('[data-action="delete"]').click()
    const confirm = page.getByRole('alertdialog')
    await expect(confirm).toBeVisible()
    await confirm.getByRole('button', { name: '删除' }).click()
    await expect(sw).toBeHidden()

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})

/**
 * PALLADIUM_V1 D2(业主要求②:「线路是所有用户都可以看到的…且测速应该是纯前端的功能」)
 * + RUTHENIUM_V1 D2(业主要求②:线路管理员单源;测速钮不在任何线路内;结果按速度与
 * 连通性着色)。
 *
 * 本旅程跑在 **user** 角色 project 上(`.state/user.json`),钉五件事:
 * ① 线路行数与服务端事实**恰等**(启用线路数,零「当前访问」行 —— V88 禁 origin 注入),
 *    而不是「界面里出现了线路」(后者对真空数据也成立 = 空转判据);
 * ② 测速 = **纯前端**且真的量出数:引导器把 `http://localhost:{port}` 登记为线路,
 *    页面 origin 是 `http://127.0.0.1:{port}` ⇒ 在浏览器眼里是**两个 origin**(origin 含
 *    host 字面)却指向同一台真网关 ⇒ 异源 no-cors 不透明成功必须给出毫秒数;
 *    TITANIUM D5b:该毫秒数 = **唯一**成功态出词(V109),禁任何可达性词;
 * ③ 统一钮恰一枚且坐在卡头 CardAction,任何行内含钮 = 回潮;
 * ④ 结果槽着语义色(V89):量出毫秒的行必须带 success/warning/destructive 之一;
 * ⑤ 测速钮座位与行互斥(业主原话「测速按钮不要在某个线路内」)。
 */
test.describe('J11b 线路清单与纯前端测速', () => {
  
// TITANIUM_V1 D5b(不变量 V109 / ADR-T2):成功态**只准**是总耗时毫秒数。
// VELUM D8b 的「可达性词」五语词面(`ingressProbeReachable`)随该档措辞一并退役 ——
// 手里有 ms 却不显示,正是业主点名的「说了半句人话」。

test('用户见全部启用线路,卡头一枚钮量出每条线路的毫秒数并着色', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const cfg = await publicConfig(page)
    // ZIRCONIUM_V1 D9 起出参 = **行对象** `{name, origin}`(线名是管理员起的那一枚),
    // 本判据吃 origin 串集 —— 若沿用旧「字符串数组」形态,`toContain` 会在
    // 「线路真的丢了」与「形状换了」两种情况下同样红 = 判据不再表达任何事实。
    const enabled = ((cfg.ingress_lines ?? []) as Array<{ origin: string }>).map(l => l.origin)
    expect(enabled, '引导器未登记备用线路 ⇒ 本判据会退化成真空对比').toContain(env.ingress.altOrigin)
    expect(enabled.length, '引导器至少登记一条线路(空态另有 vitest 判据)').toBeGreaterThan(0)

    await gotoApp(page, '/keys')
    const card = page.getByTestId('keys-ingress')
    await expect(card, '线路卡对所有用户都在位').toBeVisible()

    // VELUM D8a:值载体 = 组内可换行文本(只读 input 的无声裁切退役)
    const values = () => card.locator('[data-testid^="keys-line-value-"]')
      .evaluateAll(els => els.map(e => e.textContent?.trim() ?? ''))
    await expect
      .poll(async () => (await values()).length, '行数 == 启用线路数(零「当前访问」行,V88)')
      .toBe(enabled.length)
    await expect
      .poll(values)
      .toMatchObject(expect.arrayContaining([expect.stringContaining('localhost')]))

    const probes = card.getByTestId('keys-probe')
    await expect(probes, '统一测速钮全站恰一枚').toHaveCount(1)
    // 座位判据:钮在卡头 CardAction,且不是任何线路输入框组合件的后代
    await expect(card.locator('[data-slot="card-action"] [data-testid="keys-probe"]')).toHaveCount(1)
    expect(await card.locator('[data-slot="input-group"] [data-testid="keys-probe"]').count(),
      '测速钮不得坐进任何线路行(业主原话)').toBe(0)

    await probes.first().click()
    // 每一行都必须给出**速度值**(形状尺 = `\d+ ms`,禁任何可达性词);
    // 语义色三态(V89)不随文案改判。
    for (let i = 0; i < enabled.length; i++) {
      const slot = card.getByTestId(`keys-probe-slot-${i}`)
      await expect
        .poll(() => slot.textContent(), `第 ${i} 条线路必须给出总耗时毫秒数`)
        .toMatch(/^\d+ ?ms$/)
      const cls = await slot.getAttribute('class')
      expect(cls, `第 ${i} 条线路的槽位必须着语义色(三态三色 V89)`)
        .toMatch(/text-(success|warning|destructive)/)
    }

    // TITANIUM D4(业主要求④):接入地址值的左内距必须与官方输入框同值 ——
    // `InputGroup.vue` 的内距选择器只命中真 `<input>` 子元素,值载体换成
    // `InputGroupText` 后左缘归零(而右缘有 addon `pr-2`)⇒ 量**计算值**,三视口各量一次。
    for (const width of [375, 414, 768]) {
      await page.setViewportSize({ width, height: 800 })
      const pads = await card
        .locator('[data-testid^="keys-line-value-"]')
        .evaluateAll(els => els.map(e => parseFloat(getComputedStyle(e).paddingLeft)))
      expect(pads, '视口切换后线路行必须仍在位(否则本判据空转)').toHaveLength(enabled.length)
      for (const [i, pad] of pads.entries())
        expect(pad, `${width}px 视口第 ${i} 行左内距 ${pad}px < 10px(URL 首字符贴边)`).toBeGreaterThanOrEqual(10)
    }
    await page.setViewportSize({ width: 1280, height: 800 })

    // 失败态与成功态走同一固定宽槽:禁把结果写成新节点推动同框输入框(V59)
    await expect(card.getByTestId('keys-probe-slot-0')).toBeVisible()
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
