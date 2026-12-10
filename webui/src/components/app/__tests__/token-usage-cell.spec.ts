/**
 * HOLMIUM_V1 D2(第六十五次业主令②):Token 输入/输出图标 = **正上下箭头**。
 *
 * 现状取证:旧形态 `ArrowDownRight`/`ArrowUpRight`(斜向箭头,`TokenUsageCell.vue:26,61,69`)
 * 与缓存图标视觉混淆、语义不贴;令②要求正上下箭头 —— 输入 ↓(`ArrowDown`)、输出 ↑
 * (`ArrowUp`)。本件 = 源码级静态防线:斜向箭头任一残留即红(防回潮镜像);
 * 运行期两支箭的 `data-testid` 在位断言由 e2e `j19` 承担(渲染结果判据)。
 */
import { describe, expect, it } from 'vitest'

const source = (async () => {
  const mods = import.meta.glob<string>('../TokenUsageCell.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(mods)[0] ?? ''
})()

describe('HOLMIUM_V1 D2 Token 正上下箭头', () => {
  it('引入与渲染均为 ArrowDown / ArrowUp(正方向)', async () => {
    const code = await source
    expect(code).toContain("import { ArrowDown, ArrowUp, DatabaseZap } from 'lucide'")
    // CURIUM_V1 D3:图标经 MetricTwoLine 条目传入(item.icon),模板不再直接绑
    expect(code).toContain('icon: ArrowDown')
    expect(code).toContain('icon: ArrowUp')
  })

  it('斜向箭头零残留(ArrowDownRight / ArrowUpRight 任一出现即红)', async () => {
    const code = await source
    expect(code).not.toContain('ArrowDownRight')
    expect(code).not.toContain('ArrowUpRight')
  })

  it('双箭 testid 在位(e2e j19 运行期判据的静态锚;CURIUM D3 起经条目 testid 承载)', async () => {
    const code = await source
    expect(code).toContain("testid: 'token-input-arrow'")
    expect(code).toContain("testid: 'token-output-arrow'")
  })
})