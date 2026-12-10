import { describe, expect, it } from 'vitest'

/**
 * AMERICIUM_V1 D10(第九十二次业主令⑨):页面级「手写指标瓦片」回归闸。
 *
 * 工厂已有 `StatCards`/`KvRow`;页面再写 `<p label><p 大数>` 就是第二实现。
 * 判据只认**紧邻的 label + 大数值**形态(营销页自由排版不误伤),命中即红。
 */
const PAGES = Object.entries(import.meta.glob<string>(
  ['../**/*.vue', '!../__tests__/**'],
  { query: '?raw', import: 'default', eager: true },
)).filter(([file]) => !file.includes('__tests__'))

const RAW_STAT_TILE = /<p[^>]*class="[^"]*text-xs[^"]*text-muted-foreground[^"]*"[^>]*>[\s\S]{0,240}?<p[^>]*class="[^"]*text-(?:xl|2xl|3xl)[^"]*font-semibold[^"]*"/g

describe('页面级手写指标瓦片 (AMERICIUM D10 令⑨)', () => {
  it('零命中(走 StatCards / KvRow)', () => {
    const offenders = PAGES
      .filter(([, code]) => {
        RAW_STAT_TILE.lastIndex = 0
        return RAW_STAT_TILE.test(code)
      })
      .map(([file]) => file)
    expect(offenders, `手写指标瓦片:${offenders.join(', ')}`).toEqual([])
  })
})
