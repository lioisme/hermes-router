import { describe, expect, it } from 'vitest'

/**
 * CAESIUM_V1 D12(业主要求⑫「品牌色功能无法保存,保存按钮始终是置灰的」)。
 *
 * 根因是一字符:兄弟三卡(品牌名 / 密钥上限 / 前缀)的脏比较一律「与已存值
 * **等值** ⇒ 禁用」,而品牌色卡写成 `!==` ⇒ 管理员一改色即置灰,唯有未改时
 * 钮可点(而那一刻 PUT 无变化)⇒ 业主所见「始终置灰」。
 *
 * 判据层选择(如实登记):本页从未在 jsdom 挂载过(十余张卡 + bounds + 各域列表
 * 全需打桩),为一个字符的极性铺整套夹具不成比例 ⇒ **结构层**做逐钮等式判据
 * (扫描面自证 + 反向兜底),**行为层**归 e2e(真网关真管理员:改色 → 钮可点 →
 * 保存 → 刷新后计算色随动)。两层各测一件事,互不冒充。
 */
const SRC = Object.values(
  import.meta.glob<string>('../console/ConsoleSettingsPage.vue', {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)[0] ?? ''

/** 提交类钮(`type="submit"`)上的 `:disabled` 表达式。 */
function submitDisabledExprs(): string[] {
  const out: string[] = []
  for (const m of SRC.matchAll(/<Button\b[\s\S]{0,400}?\/?>/g)) {
    const tag = m[0]
    if (!/type="submit"/.test(tag)) continue
    const expr = /:disabled="([^"]*)"/.exec(tag)?.[1]
    if (expr) out.push(expr.replace(/\s+/g, ' '))
  }
  return out
}

describe('ConsoleSettingsPage 保存钮脏比较极性 (CAESIUM D12)', () => {
  it('扫描面自证:至少扫到三枚带脏比较的提交钮', () => {
    const exprs = submitDisabledExprs()
    expect(exprs.length, '扫描器必须确有采集面(0 = 本件空转)').toBeGreaterThanOrEqual(3)
    expect(
      exprs.filter(e => /===/.test(e)).length,
      `等值比较的钮必须 ≥3 枚(兄弟卡基准):${exprs.join(' | ')}`,
    ).toBeGreaterThanOrEqual(3)
  })

  it('极性单轨:提交钮的脏比较一律 `===`,`!==` 形态零出现', () => {
    const inverted = submitDisabledExprs().filter(e => /!==/.test(e))
    expect(
      inverted,
      `脏比较极性反了的钮(一改即禁用 = 业主所见「保存不了」):${inverted.join(' | ')}`,
    ).toEqual([])
  })

  it('品牌色钮两侧同形归一(取色器 get 回落派生色 ⇒ 不比归一即恒判脏)', () => {
    const expr = submitDisabledExprs().find(e => e.includes('brandColor'))
    expect(expr, '品牌色钮必须在场').toBeDefined()
    expect(expr, '比较两侧必须同为 trim + 小写归一').toContain('trim().toLowerCase()')
    expect(expr).toContain('=== brandColor')
  })
})
