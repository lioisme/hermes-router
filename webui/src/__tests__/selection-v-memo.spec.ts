import { describe, expect, it } from 'vitest'

/**
 * RUTHENIUM_V1 D6/V64 续:批量选择消费面的行级 `v-memo` 静态臂(RU-F5)。
 *
 * 契约(NEXUS_V2 D7 + RHODIUM D8 + OSMIUM D1):选择态 = 单 Set 原位变异 ⇒
 * 每行组件以 `v-memo="[…, batch.selected.value.has(row.id), …]"` 收敛重渲范围
 * —— 勾一行 = 恰一行重渲(batch-selection.spec 以 100 行挂载实测)。
 * 该范式**零强制**:新消费面漏写 `v-memo` 不会红,直到行数上来才被人感知卡顿。
 * 本臂把「每个 useBatchSelection 消费页必须携带行级 v-memo」钉成静态判据,
 * 新增消费面落地的同批即被点名。
 *
 * 豁免:composables 本体与测试文件(非渲染面)。
 */
const SOURCES = Object.entries(
  import.meta.glob<string>('../{pages,components}/**/*.vue', { eager: true, query: '?raw', import: 'default' }),
)

const CONSUMERS = SOURCES.filter(([, src]) => src.includes('useBatchSelection'))

describe('批量选择消费面行级 v-memo (RUTHENIUM D6/RU-F5)', () => {
  it('scan-surface-non-empty: 消费面采集非空(空 glob = 假绿)', () => {
    // FERRUM_V1 D3:提供商页面族(ProvidersPage / ProviderEditPage)退役,
    // 现役 v-memo 消费面 = 4 枚(ClientWhitelist / PlatformModels / RedeemCodes / Users)。
    // 下限随现役载体收敛,仍防「空 glob ⇒ 零违规」假绿。
    expect(CONSUMERS.length).toBeGreaterThanOrEqual(4)
  })

  it('每个 useBatchSelection 消费组件必须携带行级 v-memo', () => {
    const missing = CONSUMERS.filter(([, src]) => !src.includes('v-memo'))
    expect(
      missing,
      `重渲范围未收敛(勾一行 = 全表重渲): ${missing.map(([f]) => f).join(', ')}`,
    ).toEqual([])
  })
})
