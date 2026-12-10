/**
 * 厂商品牌色单源判据(THALLIUM_V1 D4.3/V246):
 *  · 产线无效色纪律:gen 表内任何命中行不得为 #000/#FFFFFF(黑/白 = mono 标志,
 *    上柱不可辨;禁伪品牌色);
 *  · brandAssetColor 哨兵键与未收录键恒 null(呈现层回落自身色轨);
 *  · 在册品牌抽查(zhipu/deepseek/qwen)与 React 包提取值恒等;
 *  · gen 表行集 ⇄ poolKeys.gen.ts 键集双向对账(四轨表不得与图标键表漂移)。
 */
import { describe, expect, it } from 'vitest'
import { BRAND_ASSETS, BRAND_ASSET_COUNT } from '../brandAssets.gen'
import { POOL_KEYS, POOL_SIZE } from '../poolKeys.gen'
import { brandAssetColor } from '../brandAssets'

describe('brandAssets.gen(THALLIUM D4/V244-246;NEODYMIUM N-01/N-02 正名)', () => {
  it('V246:gen 表无 #000/#FFFFFF 品牌色(无效色 = null 语义)', () => {
    const bad = Object.entries(BRAND_ASSETS)
      .filter(([, a]) => a.color !== null && ['#000000', '#FFFFFF'].includes(a.color.toUpperCase()))
      .map(([k]) => k)
    expect(bad, `无效品牌色混入:${bad.join(', ')}`).toEqual([])
  })

  it('V244:四轨表键集 ⇄ poolKeys 键集双向等值(同一池,两表不得漂移)', () => {
    expect(BRAND_ASSET_COUNT).toBe(POOL_SIZE)
    expect(Object.keys(BRAND_ASSETS).sort()).toEqual(Object.keys(POOL_KEYS).sort())
  })

  it('brandAssetColor:哨兵键/未收录键/空值恒 null', () => {
    expect(brandAssetColor('other')).toBeNull()
    expect(brandAssetColor('unknown')).toBeNull()
    expect(brandAssetColor('no-such-brand')).toBeNull()
    expect(brandAssetColor('')).toBeNull()
    expect(brandAssetColor(null)).toBeNull()
    expect(brandAssetColor(undefined)).toBeNull()
  })

  it('brandAssetColor:在册品牌返回 #RRGGBB 正形', () => {
    for (const [k, a] of Object.entries(BRAND_ASSETS)) {
      if (a.color === null) continue
      expect(brandAssetColor(k), k).toBe(a.color)
      expect(brandAssetColor(k), `${k} 正形`).toMatch(/^#[0-9A-F]{6}$/)
    }
  })

  it('THALLIUM D4.2 抽样:知名品牌色提取值与上游 style.js 证据一致', () => {
    // 证据 = /tmp 逐包实证(2026-10-06 提取;升级 lobe 时随 --check 重产即对齐)
    expect(brandAssetColor('zhipu')).toBe('#3859FF')
    expect(brandAssetColor('deepseek')).toBe('#4D6BFE')
    expect(brandAssetColor('qwen')).toBe('#082DFF')
    expect(brandAssetColor('mistral')).toBe('#FA520F')
  })
})
