import { describe, expect, it } from 'vitest'
import { POOL_KEYS } from '@/lib/poolKeys.gen'

/**
 * STRONTIUM_V1 D3(V370,业主令⑤):生态带图标恒首尾相连、自然流动、零空缺
 * + **TERBIUM_V1 D6(第六十三次业主令⑰「禁止手写手搓,必须使用成熟的开源方案」)**:
 * 自研 CSS 跑马灯整链退役,换 `vue3-marquee`(ADR-TB-1)。
 *
 * 判据分层:
 * ① 源码级(本文件,可机器判定):零手写关键帧动画、零自研轨道类、组件确用
 *    `vue3-marquee`、两轨反向声明(direction normal/reverse)、tile 几何
 *    (px-2 间距内化 + size-12 恒宽)在位 —— 「手写回潮」「方向缺失」「间距外挂」皆红;
 * ② DOM 级无缝(连续周期内图标不断连)由 e2e 截图断言承载(AC-17),
 *    不依赖 jsdom 布局 —— vue3-marquee 的克隆在无布局环境下不可靠渲染。
 */
const RAW = (async () => {
  const mods = import.meta.glob<string>('../EcosystemMarquee.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(mods)[0] ?? ''
})()

describe('EcosystemMarquee 无缝几何(V370 + TERBIUM D6 换源)', () => {
  it('TERBIUM D6(令⑰):零手写动画;组件确用 vue3-marquee;两轨反向声明', async () => {
    const code = await RAW
    expect(code, '自研关键帧动画回潮').not.toContain('@keyframes')
    expect(code, '自研轨道类回潮(.marquee-track)').not.toContain('marquee-track')
    expect(code, 'vue3-marquee 组件 import 在位').toContain("from 'vue3-marquee'")
    expect(code, '两轨反向声明(direction normal = 向左)').toContain('direction="normal"')
    expect(code, '两轨反向声明(direction reverse = 向右)').toContain('direction="reverse"')
  })

  it('TERBIUM D6(令⑰):tile 几何保持 —— 间距内化(px-2) + 恒宽(size-12) + 登记锚在位', async () => {
    const code = await RAW
    // 每轨 tile 载体出现 ≥ 1 次(两轨)且含几何类与 m01 登记锚
    expect(code.match(/data-marquee-tile/g)?.length ?? 0).toBeGreaterThanOrEqual(2)
    expect(code).toContain('px-2')
    expect(code).toContain('size-12')
    expect(code).toContain('data-marquee-wall')
    // 零 gap 类轨道(间距内化 ⇒ 回绕闭合;旧 track gap-4 形态不得回潮)
    expect(code).not.toContain('marquee-track')
  })

  it('取材恒有量(轨道非空 = 首尾相连有载体)', () => {
    expect(Object.keys(POOL_KEYS).length).toBeGreaterThan(100)
  })
})
