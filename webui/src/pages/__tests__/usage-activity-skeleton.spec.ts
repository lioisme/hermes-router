/**
 * CURIUM_V1 D4(第九十三次业主令③ / CU-09)+ SEABORGIUM_V1 D1(令①)+ 
 * LANTHANUM_V1 D1(WO-110 TG10,Q-1):用量总览活跃度板块**预加载尺寸单源**。
 * 源码级静态防线:加载骨架 = **覆盖式** `absolute inset-0` 盖在恒挂载的内容盒上
 * —— 高度恒等于内容盒真高(拉伸几何下高度是提交宽的函数,页面侧公式复算必跳变),
 * CURIUM「两态零跳变」由构造保持;**零宽度观察源**(页面零 RO,宽度唯一观察源
 * 在组件内);旧 CURIUM 公式 `heatmapContentHeightPx` 随拉伸几何退役。
 */
import { describe, expect, it } from 'vitest'

const source = (async () => {
  const mods = import.meta.glob<string>('../UsagePortalPage.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(mods)[0] ?? ''
})()

describe('UsagePortalPage 活跃度骨架尺寸单源(CURIUM D4 + SEABORGIUM D1 + LANTHANUM D1)', () => {
  it('骨架 = 覆盖式(内容盒真高;公式退役,零宽度观察源)', async () => {
    const code = await source
    expect(code).toContain('data-testid="usage-activity-skeleton"')
    // 覆盖式判据:骨架盖在内容盒上(inset-0),高度随内容盒真高
    expect(code).toContain('absolute inset-0 z-10')
    // 旧 CURIUM 公式退役(拉伸几何下页面侧公式必跳变;组件恒挂载替代公式)
    expect(code).not.toContain('heatmapContentHeightPx')
    expect(code).not.toContain('activitySkeletonHeight')
    // 零宽度观察源:容器宽 RO / activityHost 锚禁回潮(SEABORGIUM D1 判据续用)
    expect(code).not.toContain('ref="activityHost"')
    expect(code).not.toContain('useResizeObserver')
  })

  it('活跃度槽零手写固定高度(旧形态回归即红)', async () => {
    const code = await source
    expect(code).not.toContain('h-40')
  })
})
