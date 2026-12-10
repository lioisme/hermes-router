/**
 * SEABORGIUM_V1 D1(第一百零三次业主令①):窗口缩放性能回归门(静态防线)。
 *
 * 业主报「窗口缩放时严重卡顿」根因 = ①热图格宽吃容器宽(AMERICIUM D1)⇒ 每次
 * 跨档位全量重建 364 格 @unovis 引擎;②StackTable widthObserver 每像素 reapply;
 * ③用量页第二宽源。本门以源码级判据钉死三处修复不回潮(与仓内 `?raw` 静态防线
 * 同范式,如 usage-activity-skeleton.spec)。
 *
 * LANTHANUM_V1 D1 改判留痕(WO-110 TG10,业主 2026-11-05 拍板 Q-1「视觉基线
 * 对齐」):SEABORGIUM 的「几何恒 = 常量」判据随业主令退役(拉伸恢复,基线
 * ba82b8dc 为裁定正例);性能关切**不改由几何固定承接,改由提交时机承接** ——
 * 格宽只随 `useStableWidth` 两级节流提交宽变化(resize 风暴/侧栏折叠 ⇒ 引擎
 * 重渲 ≤2 次,零逐帧重建)。本臂改判 = 判据换源,不是阈值放宽。
 */
import { describe, expect, it } from 'vitest'

const heat = (async () => {
  const m = import.meta.glob<string>('../ActivityHeatmap.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()
const table = (async () => {
  const m = import.meta.glob<string>('../StackTable.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()

describe('UNQUADBIUM 令⑩ 热图性能反回潮门(引擎/JS 几何退役;LANTHANUM 拉伸基线续用)', () => {
  it('ActivityHeatmap: 纯 CSS 网格 —— 引擎/宽度观察/钉几何禁回潮', async () => {
    const code = await heat
    expect(code).not.toContain('@unovis')
    expect(code).not.toContain('VisHeatmap')
    expect(code).not.toContain('useStableWidth')
    expect(code).not.toContain('useResizeObserver')
    expect(code).not.toContain('useRevealGate')
    expect(code).not.toContain('heatmapCellPx')
    // 拉伸基线续用(LANTHANUM Q-1):minmax 地板轨道
    expect(code).toContain('minmax(10px, 1fr)')
  })

  it('StackTable: 同档带宽变化带宽度增量守卫(亚像素/稳态零 reapply)', async () => {
    const code = await table
    expect(code).toContain('Math.abs(w - lastContainerPx) < 1')
  })

  it('UsagePortalPage: 活跃度第二宽源禁回潮(usage-activity-skeleton.spec 同源守,此处再钉一臂)', async () => {
    const m = import.meta.glob<string>('../../../pages/UsagePortalPage.vue', { query: '?raw', import: 'default', eager: true })
    const code = Object.values(m)[0] ?? ''
    expect(code).not.toContain('ref="activityHost"')
    expect(code).not.toContain('useResizeObserver')
  })
})
