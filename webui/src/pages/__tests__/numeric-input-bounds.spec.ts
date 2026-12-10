/**
 * LANTHANUM_V1 D2(WO-110 TG10「数值输入支持小数与精度/范围/步长/校验」)静态防线。
 *
 * 判据(源码级,与仓内 `?raw` 静态门同范式):
 *  - 设置页每枚 NumberInput 都吃服务端 bounds 快照(`v-bind="numBounds(...)"`),
 *    首道约束不再只靠禁用保存钮;TIMEOUT_FIELDS 收齐 legCooldown(漏项补齐);
 *  - 金额类输入带 0.01 步长(键入不受影响,±/箭头键按分步进);
 *  - 提现魔数 max 退役(上限服务端权威),提交守卫显式 >0;
 *  - 订阅计划域死导出清零。
 *  小数合法性口径(Q-5):金额/价格/倍率/比率=小数合法;计数/TTL/端口/permille
 *  = 整数域保持整数校验(numericInvalid Number.isInteger 不放宽)。
 */
import { describe, expect, it } from 'vitest'

// import.meta.glob 只吃字面量模式 ⇒ 四枚直呼(仓库 ?raw 静态门同范式)
const settingsCode = (async () => {
  const m = import.meta.glob<string>('../console/ConsoleSettingsPage.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()
const walletCode = (async () => {
  const m = import.meta.glob<string>('../WalletPage.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()
const checkoutCode = (async () => {
  const m = import.meta.glob<string>('../CheckoutPage.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()
const schemasCode = (async () => {
  const m = import.meta.glob<string>('../../forms/schemas.ts', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()

describe('数值输入 bounds 首道接线(TG10 D2)', () => {
  it('ConsoleSettingsPage: 每枚 NumberInput 都挂 numBounds(快照单源)', async () => {
    const code = await settingsCode
    const inputs = code.match(/<NumberInput/g)?.length ?? 0
    const wired = code.match(/v-bind="numBounds\(SETTINGS_KEYS\./g)?.length ?? 0
    expect(inputs, '页面存在数值输入').toBeGreaterThan(30)
    expect(wired, '每枚 NumberInput 一枚 v-bind(一比一,零漏接)').toBe(inputs)
    // legCooldown 漏出域校验数组(仅服务端 400 把守)已补齐
    expect(code).toContain('value: legCooldown, key: SETTINGS_KEYS.legCooldownSecs')
  })

  it('WalletPage: 提现金额 = 0.01 步长 + 显式 >0 守卫 + 魔数 max 退役', async () => {
    const code = await walletCode
    expect(code).toContain(':step="0.01"')
    expect(code).toContain(':min="0.01"')
    expect(code).not.toContain('9999999')
    expect(code).toContain('withdrawAmount.value <= 0')
  })

  it('CheckoutPage: 充值金额 = 0.01 步长(界 = 通道 bounds)', async () => {
    const code = await checkoutCode
    expect(code).toContain(':step="0.01"')
    expect(code).toContain(':min="bounds.min"')
  })

  it('forms/schemas: 订阅计划域死导出清零', async () => {
    const code = await schemasCode
    expect(code).not.toContain('planLimitField')
    expect(code).not.toContain('cyclePriceField')
    expect(code).not.toContain('quotaWindowSchema')
    expect(code).not.toContain('optionalFieldInvalid')
  })
})
