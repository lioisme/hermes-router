/**
 * WO-151 业主令④:骨架屏**落后/漂移**根治的源码级防线。
 *
 * 病灶(业主例证):全局用量总览 KPI 实际 10 板块(WO-149 追加流量/节约流量两卡),
 * 骨架仍硬编码 `v-for="i in 8"` ⇒ 加载态少一排。根因 = 骨架数量手写、与数据源
 * (kpis 数组)无绑定。修法 = **派生化**:骨架数量取 `kpis.length`/`kpiItems.length`,
 * 构造上免疫「追加卡片忘改骨架」。本 spec 钉死派生形态,硬编码回潮即红。
 */
import { describe, expect, it } from 'vitest'

const pageSource = async (file: string): Promise<string> => {
  const mods = import.meta.glob<string>('../**/*.vue', { query: '?raw', import: 'default', eager: true })
  return mods[file] ?? ''
}

describe('骨架数量派生化(WO-151 业主令④)', () => {
  it('全局用量总览:KPI 骨架数 = kpis.length(StatCards loading 派生)', async () => {
    const code = await pageSource('../console/UsageAdminPage.vue')
    expect(code).toContain(':skeleton-count="kpis.length"')
    expect(code).toContain(':loading="summaryHandle.phase.value === \'loading\' || !speedHandle.loadedOnce.value"')
    // 旧「八卡」硬编码回潮即红(追加卡片后骨架不同步的根因形态)
    expect(code).not.toContain('v-for="i in 8"')
  })

  it('用量门户:KPI 骨架数 = kpiItems.length(StatCards loading 派生)', async () => {
    const code = await pageSource('../UsagePortalPage.vue')
    expect(code).toContain(':skeleton-count="kpiItems.length"')
    expect(code).toContain(':loading="kpiHandle.phase.value === \'loading\'"')
    // WO-152(业主):旧形 `if (!s) return []` ⇒ 加载态骨架 0 枚、五板块整段消失。
    // 五卡必须构造上恒 5 项(无数据值 = —)。
    expect(code).not.toContain('if (!s) return []')
    expect(code).toContain('EMPTY_VALUE')
  })

  it('个人资料:用量 KPI 骨架数 = usageKpis.length(StatCards loading 派生)', async () => {
    const code = await pageSource('../UserProfilePage.vue')
    expect(code).toContain(':loading="usageHandle.phase.value === \'loading\'"')
    expect(code).toContain(':skeleton-count="usageKpis.length || 5"')
  })
})
