/**
 * LANTHANUM_V1 D3(WO-110 TG10「全量表格列垂直居中」)回归钉。
 *
 * 事实链:`ui/table` 基元 TableCell/TableHead 的 `align-middle` 是全站表格
 * **垂直居中的唯一承载**(columns.ts LUTETIUM_V2 D7 判源链:列档不再有任何
 * 文本方向声明);StackTable 卡片档(≤46rem)的 `align-items: flex-start` 是
 * 「标签上、值下」堆叠卡**有意设计**(非对齐缺陷,在册豁免);LatencyCell 的
 * 装饰竖线 `items-start` 同为有意豁免(件内注释留痕)。
 * 本钉守:①基元 `align-middle` 不漂移(漂移 = 全站 27 表纵向齐平失守);
 * ②业务面无 `align-top`/`vertical-align` 第二把尺。
 */
import { describe, expect, it } from 'vitest'

const cellCode = (async () => {
  const m = import.meta.glob<string>('../TableCell.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()
const headCode = (async () => {
  const m = import.meta.glob<string>('../TableHead.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()
const stackCode = (async () => {
  const m = import.meta.glob<string>('../../../app/StackTable.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(m)[0] ?? ''
})()

describe('表格垂直居中单源(TG10 D3)', () => {
  it('基元 TableCell/TableHead 恒含 align-middle(唯一纵向承载,禁漂移)', async () => {
    expect((await cellCode).length, '源码非空').toBeGreaterThan(200)
    expect(await cellCode).toContain('align-middle')
    expect(await headCode).toContain('align-middle')
  })

  it('全链零第二把尺:StackTable 无 align-top/vertical-align 声明', async () => {
    const code = await stackCode
    expect(code.length, '源码非空').toBeGreaterThan(1000)
    expect(code).not.toContain('align-top')
    expect(code).not.toContain('vertical-align')
  })
})
