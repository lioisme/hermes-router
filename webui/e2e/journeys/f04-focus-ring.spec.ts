import { expect, test } from '@playwright/test'
import { collectConsoleErrors, gotoApp } from '../fixtures/helpers'

/**
 * PALLADIUM_V1 D3(业主要求③ · 不变量 V85:在用环单载体)的**真机墨迹判据**。
 *
 * 为什么必须住在这里而不是单测:jsdom 从不加载本站样式表 ⇒ `getComputedStyle` 在 vitest 里
 * 读不到级联结果,「内层有没有被上漆」这类缺陷**结构上不可见**(本仓已多次栽在
 * 「规则在文件里 ≠ 会生效」)。
 * 结构面对账由 `lib/__tests__/ring-single-carrier.spec.ts` 守,两半合起来才是完整验收。
 *
 * 业主所见症状的确切形状:框里有复制/测速/显隐钮时,「中间的分割线也高亮」。
 * 基元里并不存在分割线 class(全仓 `divide-x`/`border-s` 于 `ui/` 之外零命中),
 * 那条亮线是**内层 input 自己的一圈 3px box-shadow** 外扩到与 addon 的接缝上。
 *
 * ⚠ 判据形态 = **差值 + 等过渡落定**,不是「等于 none」、也不是「取一次快照」:
 *  ① 基元自带 `shadow-xs`(实测非零串)⇒ 任何「未聚焦应为 none」的写法必然误红(本批实踩);
 *  ② 控件普遍挂 `transition-all` ⇒ 聚焦后**立刻**读计算值会读到半程的环
 *     (实测 `0px 0px 0px 0.0983932px`)⇒ 一次性快照同样误红
 *     (CAESIUM 执行记录第 7 条在册:有过渡的属性禁止取一次快照判定)。
 * 量程自证的合法形态 = 聚焦前后**必须不同**,再验新增层的形状(3px 扩散环)。
 */

async function boxShadowOf(loc: import('@playwright/test').Locator): Promise<string> {
  return loc.evaluate((el: Element) => getComputedStyle(el).boxShadow)
}

/** 本站在用环的唯一形态:`box-shadow: 0 0 0 3px …`(`index.css` V51/V85 无层块)。 */
const RING_SPREAD = '0px 0px 0px 3px'

async function shadowUntilRing(loc: import('@playwright/test').Locator): Promise<string> {
  await expect
    .poll(() => boxShadowOf(loc), '在用环必须在过渡落定后出现 3px 扩散层')
    .toContain(RING_SPREAD)
  return boxShadowOf(loc)
}

test.describe('F04 在用环单载体', () => {
  test('组合件只让容器持环,裸输入框照常亮环', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/keys')

    // VELUM_V1 D8a:线路行值载体已换**可换行文本**(只读 input 的无声裁切退役)
    // ⇒ 组合件环判据改指同一页上唯一现成的「组合件 + 可聚焦 input」= 行复制弹层
    // 的明文行(判据量的是环的载体归属,不是某一个具体行)。
    await page.locator('[data-testid^="row-more"]').first().click()
    await page.locator('[data-action="view"]').click()
    const group = page.getByTestId('key-plaintext-row')
    const inner = group.locator('input')
    await expect(group, '明文行必须是组合件(容器持边框)').toBeVisible()

    const idleGroup = await boxShadowOf(group)
    const idleInner = await boxShadowOf(inner)

    // ② 聚焦内层:容器长出环(过渡落定后验),内层与静止态**逐字相等**(旧形态两处都亮)
    await inner.focus()
    await expect(inner).toBeFocused()
    const litGroup = await shadowUntilRing(group)
    expect(litGroup, '容器阴影未发生任何变化 ⇒ 量程不足,本判据不可证').not.toBe(idleGroup)
    expect(await boxShadowOf(inner), '组内元素二次上漆回潮 ⇒ 接缝读出一条亮线(业主要求③)').toBe(idleInner)

    // ②′ 关掉明文弹层(模态宿主唯一 ⇒ 不关则 ③ 的创建弹层开不出来)
    await page.getByTestId('key-plaintext-close').click()
    await expect(group).toBeHidden()

    // ③ 反向不变:创建弹层里的裸 `Input`(不在组合件内)聚焦必须亮环
    await page.getByTestId('keys-create').click()
    const plain = page.locator('#key-name')
    await expect(plain).toBeVisible()
    // 弹层开面会自动聚焦首个字段 ⇒ 先显式失焦再取静止态(否则量程为 0,判据自红)
    await plain.blur()
    await expect.poll(() => boxShadowOf(plain)).not.toContain(RING_SPREAD)
    const plainIdle = await boxShadowOf(plain)
    await plain.focus()
    const litPlain = await shadowUntilRing(plain)
    expect(litPlain, '修法不得变成「把环关掉」').not.toBe(plainIdle)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  /**
   * OTP 六格的分割线是**字面**边框(`InputOTPSlot.vue` 每格 `border-y border-r`,首格 `border-l`),
   * 旧形态一条 `[data-slot='input-otp']:focus-within [data-slot='input-otp-slot']` 把六格
   * **全**刷成品牌色 ⇒ 与业主点名的「分割线也高亮」同物同因。
   * `/verify-email` 无守卫(`router/index.ts:38-40` 无 requiresAuth/guestOnly)⇒ 零发信依赖
   * 即可真机测量,不必为省一次登录把判据降级成结构面。
   * ⚠ 焦点必须打在**隐藏的 input**(`data-input-otp`)上:六个格是覆盖层,
   *   点格会被 input 拦截 pointer 事件而无限重试到超时(本批实测)。
   */
  test('OTP 只点亮活动格,其余五格不上环', async ({ page }) => {
    await gotoApp(page, '/verify-email')
    const slots = page.locator('[data-slot="input-otp-slot"]')
    await expect(slots, '验证码框未渲染 ⇒ 本判据失去载体(页面形状变了)').toHaveCount(6)

    const shadows = () => slots.evaluateAll(els => els.map(el => getComputedStyle(el).boxShadow))
    const idle = await shadows()

    await page.locator('input[data-input-otp]').focus()
    // 差值判据:六格里**只有活动那一格**长出扩散环(旧形态六格齐变 = 整排亮边)
    await expect
      .poll(async () => {
        const now = await shadows()
        return now.filter((s, i) => s !== idle[i] && s.includes(RING_SPREAD)).length
      }, '活动格必须上环')
      .toBe(1)
    const now = await shadows()
    expect(now.findIndex((s, i) => s !== idle[i]), '发生变化的应是首格(当前活动格)').toBe(0)
    expect(now.filter((s, i) => s !== idle[i]).length, '非活动格一律不得变化').toBe(1)
  })
})
