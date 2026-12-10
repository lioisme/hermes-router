import { describe, expect, it } from 'vitest'
import { BRAND_ASSETS, BRAND_ASSET_COUNT } from '@/lib/brandAssets.gen'
import { POOL_KEYS } from '@/lib/poolKeys.gen'
import {
  VENDOR_CATEGORIES,
  filterVendorCatalog,
  officialHost,
  ecosystemCatalog,
} from '@/lib/domain/ecosystemCatalog'

/**
 * 模型厂商图鉴投影判据(XENON_V1 D8,业主第四十次后令④)。
 * 锁四件事:
 *  ① **全池可枚举**(V255):目录条数 = 池键数,零裁剪 —— 「用到哪些才拉取」的反面;
 *  ② **素材轨自洽**(V254/V261):有变体位才有 symbol id;图标键必在池内;
 *  ③ **元数据直出**:title/url/category 三轨来自上游 mdx,缺 = null 不补默认值;
 *  ④ **筛选只收窄视图**:关键词命中权威名或池键,分类 = 上游闭集三值。
 */
describe('ecosystemCatalog = 全池目录投影(XENON D8;NEODYMIUM N-04 正名)', () => {
  const entries = ecosystemCatalog()

  it('① 全池可枚举:lobe 通道且带项目元数据的键投影(UNHEXTRIUM W2:dashboard/派生键不入图鉴)', () => {
    const dashboardKeys = Object.entries(BRAND_ASSETS)
      .filter(([, a]) => a.channel === 'dashboard')
      .map(([k]) => k)
    expect(entries.length).toBe(BRAND_ASSET_COUNT - dashboardKeys.length)
    expect(new Set(entries.map(e => e.key)).size).toBe(entries.length)
    for (const e of entries) {
      expect(POOL_KEYS[e.key], `${e.key} 不在池内`).toBeTruthy()
      expect(BRAND_ASSETS[e.key]!.channel, `${e.key} 通道非 lobe`).toBe('lobe')
      expect(BRAND_ASSETS[e.key]!.title, `${e.key} 无项目元数据`).not.toBeNull()
      expect(BRAND_ASSETS[e.key]!.category, `${e.key} 无项目分类`).not.toBeNull()
      expect(e.key.endsWith('-badge'), `${e.key} 为内部派生字形键`).toBe(false)
    }
    for (const k of dashboardKeys) {
      expect(entries.map(e => e.key), `dashboard 键 ${k} 不得入图鉴`).not.toContain(k)
    }
  })

  it('② 素材轨自洽:变体位 ⇒ 有 symbol;无位 ⇒ 恒 null(禁空方块)', () => {
    for (const e of entries) {
      const a = BRAND_ASSETS[e.key]!
      expect(e.wordmark, `${e.key} 字标`).toBe(a.text ? `t:${e.key}` : null)
      expect(e.cnWordmark, `${e.key} 中文横标`).toBe(a.textCn ? `c:${e.key}` : null)
      expect(e.emblem, `${e.key} 徽记`).toBe(a.brand ? `b:${e.key}` : null)
      expect(['color', 'mono']).toContain(e.tier)
    }
    // 三条变体轨都非空(产线 off-by-one 回潮会让徽记轨整条变空 —— 在册病灶 F-02)
    expect(entries.filter(e => e.wordmark).length).toBeGreaterThan(300)
    expect(entries.filter(e => e.emblem).length).toBeGreaterThan(10)
    expect(entries.filter(e => e.cnWordmark).length).toBeGreaterThan(5)
  })

  it('③ 元数据直出:title 恒非空(缺回落键)、url/category 缺 = null 不造值', () => {
    for (const e of entries) {
      expect(e.title.length).toBeGreaterThan(0)
      if (e.category) expect(VENDOR_CATEGORIES).toContain(e.category)
    }
    // 上游 355/355 目录均带 mdx frontmatter(UNHEXTRIUM W2 实证)⇒ 覆盖率断言防池升级静默丢元数据
    expect(entries.filter(e => e.category).length).toBeGreaterThan(300)
    expect(entries.filter(e => e.officialUrl).length).toBeGreaterThan(300)
  })

  it('④ 序 = 权威名 NOCASE 再键(R8 列表名称序同律)', () => {
    const sorted = [...entries].sort((a, b) => a.title.localeCompare(b.title) || a.key.localeCompare(b.key))
    expect(entries.map(e => e.key)).toEqual(sorted.map(e => e.key))
  })

  it('筛选只收窄视图:关键词吃权威名/池键,分类 = 上游闭集', () => {
    expect(filterVendorCatalog(entries, '', '').length).toBe(entries.length)
    const openai = filterVendorCatalog(entries, '', 'Provider')
    expect(openai.length).toBeGreaterThan(0)
    expect(openai.every(e => e.category === 'Provider')).toBe(true)
    // 大小写不敏感 + 池键可命中
    const byTitle = filterVendorCatalog(entries, 'AGNES', '')
    expect(byTitle.map(e => e.key)).toContain('agnesai')
    const byKey = filterVendorCatalog(entries, 'deepseek', '')
    expect(byKey.map(e => e.key)).toContain('deepseek')
    expect(filterVendorCatalog(entries, 'zzz-not-a-vendor', '').length).toBe(0)
  })

  it('officialHost:合法 URL → host;缺省/非法 → null(禁伪造链接)', () => {
    expect(officialHost('https://openai.com')).toBe('openai.com')
    expect(officialHost('https://huggingface.co/Qwen')).toBe('huggingface.co')
    expect(officialHost(null)).toBeNull()
    expect(officialHost('')).toBeNull()
    expect(officialHost('not a url')).toBeNull()
  })
})
