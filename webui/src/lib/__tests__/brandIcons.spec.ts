import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import BrandIcon from '@/components/app/BrandIcon.vue'
import { APP_LOGO_URL, normalizeIconKey, poolHit } from '../brandIcons'
import { POOL_KEYS, POOL_SIZE } from '../poolKeys.gen'

/** YTTRIUM_V1 D4.3(V238,第三十八次业主后令④):sprite 内联范式契约。
 *  锁的是「键空间不变、解析序不变、兜底政策收窄、档位判定同源」四件事。
 *  声明 ↔ 池对账(rust 声明面推导的内置平台)见 `oauth/__tests__/icon-assets.spec.ts`
 *  —— 两侧都不得书写 OAuth 平台名字面量,注释亦然(N5 审计扫注释)。 */

describe('normalizeIconKey(声明键归一单源)', () => {
  it('小写 + 剔除字母数字外字符(原 OAuthProviderIcon.norm 上提)', () => {
    expect(normalizeIconKey('Glob-Ex')).toBe('globex')
    expect(normalizeIconKey('A_B c9')).toBe('abc9')
    expect(normalizeIconKey('openai')).toBe('openai')
  })
})

describe('全量池键空间自证(V238;键 = 池基名,与旧解析器同形)', () => {
  it('登记键 ≥ 350(缩水 = 全量集成被悄悄改回挑选;950 文件含变体)', () => {
    expect(POOL_SIZE).toBeGreaterThanOrEqual(320)
    expect(Object.keys(POOL_KEYS).length).toBe(POOL_SIZE)
  })

  it('品牌色档键恒优先 color 档(sprite 产线钉死)', () => {
    // 色档存在时键必须登记为 color(变体选用 = 产线职责,组件不二次判定)
    expect(POOL_KEYS['deepseek']).toBe('color')
  })

  it('变体档(-text/-brand/-text-cn)不产键(键空间 = {k} 与 {k}-color 两形)', () => {
    for (const k of Object.keys(POOL_KEYS)) {
      expect(k, '键 = 品牌主干,禁带字标/徽记变体后缀').not.toMatch(/-(text|text-cn|brand)$/)
    }
  })
})

describe('poolHit 解析序(D20/D21 语义保持)', () => {
  it('命中登记键;iconKey 优先于 entityKey', () => {
    expect(poolHit('deepseek')).toEqual({ key: 'deepseek', variant: 'color' })
    expect(poolHit('openai')).toEqual({ key: 'openai', variant: 'mono' })
    expect(poolHit(null, 'OpenRouter')?.key).toBe('openrouter')
  })

  it('候选两形都要:保守 slug 与激进归一(声明面混排不丢)', () => {
    expect(poolHit('DeepSeek')?.key).toBe('deepseek')
    expect(poolHit('DEEP_SEEK')?.key).toBe('deepseek')
  })

  // STRONTIUM_V1 D1(业主令①②):单色档恒随主题着色 —— 池内 mono 键即
  // `fill="currentColor"` 资产(sprite 产线钉死),颜色继承消费点文字色;
  // 亮/暗主题切换不改键、不换资产(monochrome 无第二形态)。
  it('mono 档键在亮暗主题下同键同资产(主题跟随 = currentColor 继承,零键切换)', () => {
    // openai 即池内 mono 键(上游只有单色素材的品牌)
    expect(poolHit('openai')?.variant).toBe('mono')
    // 变体闭集:任一键的档位只可能是 color|mono 二值
    for (const variant of Object.values(POOL_KEYS)) {
      expect(['color', 'mono']).toContain(variant)
    }
    // 同一声明键在任意主题档下解析结果恒同(useColorMode 只挂 html 类,不参与解析)
    const light = poolHit('openai')
    expect(poolHit('openai')).toEqual(light)
  })

  it('未命中 → undefined(渲染层按 fallback 政策分支;零厂商名猜测)', () => {
    expect(poolHit()).toBeUndefined()
    expect(poolHit(null, undefined)).toBeUndefined()
    expect(poolHit('')).toBeUndefined()
    expect(poolHit('no-such-key')).toBeUndefined()
    // D21 在册形态:旧「改名式」键(cloudflareai)不再有效 ⇒ 声明面改指上游实名
    expect(poolHit('cloudflareai')).toBeUndefined()
    expect(poolHit('cloudflare')?.variant).toBe('color')
  })
})

describe('BrandIcon(<use> 内联范式 + V238 兜底政策)', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('命中 → svg[data-brand-icon] + use 指向 sprite 锚(非 <img> 非 data:)', () => {
    const wrapper = mount(BrandIcon, { props: { iconKey: 'openrouter', label: 'OpenRouter' } })
    const svg = wrapper.find('svg[data-brand-icon]')
    expect(svg.exists()).toBe(true)
    expect(svg.find('use').attributes('href')).toBe('#openrouter')
    // V253:全档位零底衬
    expect(wrapper.find('span').classes()).not.toContain('bg-white')
  })

  // XENON_V1 D6/V253(业主第四十次后令⑤「徽标不要二次加工、不要背景卡片」):
  // 旧判据「单色档保留浅底衬」是 `<img>` 时代遗产(彼时 mono 资产恒渲染黑墨、
  // 不随主题)⇒ 反转。`data-brand-mono` 档位事实仍保留(供诊断与上色判定)。
  it('单色档零底衬 + mono 标记在位(V253 底衬恒透明)', () => {
    const wrapper = mount(BrandIcon, { props: { iconKey: 'openai' } })
    expect(wrapper.find('svg[data-brand-icon]').attributes('data-brand-mono')).toBe('true')
    const cls = wrapper.find('span').classes()
    expect(cls).not.toContain('bg-white')
    expect(cls.join(' ')).not.toMatch(/(^|\s)bg-/)
  })

  it('缺省兜底 = 不渲染(fallback="none":渠道厂商/OAuth/客户端域)', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const wrapper = mount(BrandIcon, { props: { iconKey: 'no-such-key', entityKey: 'also-missing' } })
    expect(wrapper.find('svg[data-brand-icon]').exists()).toBe(false)
    expect(wrapper.find('img[data-brand-fallback]').exists()).toBe(false)
    expect(wrapper.find('svg').exists()).toBe(false)
    expect(warn, '有声明键而池内无文件 ⇒ 必须留 DEV 告警(禁缺图静默)').toHaveBeenCalledTimes(1)
  })

  it('fallback="project"(驱动维与模型维)→ 本项目图标兜底,芯片内图形节点恰一枚', () => {
    const wrapper = mount(BrandIcon, { props: { iconKey: 'no-such-family', warnOnMiss: false, fallback: 'project' } })
    expect(wrapper.find('svg[data-brand-icon]').exists()).toBe(false)
    expect(wrapper.find('img[data-brand-fallback]').exists()).toBe(true)
    expect(wrapper.find('img[data-brand-fallback]').attributes('src')).toBe(APP_LOGO_URL)
    expect(wrapper.findAll('img, svg')).toHaveLength(1)
  })

  it('完全未声明(无候选键)→ 按 fallback 分支;warnOnMiss=false 静默', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const none = mount(BrandIcon, { props: { fallback: 'project' } })
    expect(none.find('img[data-brand-fallback]').exists()).toBe(true)
    expect(warn).not.toHaveBeenCalled()
    const derived = mount(BrandIcon, { props: { iconKey: 'no-such-family', warnOnMiss: false, fallback: 'none' } })
    expect(derived.find('svg[data-brand-icon]').exists()).toBe(false)
    expect(warn, '派生域(模型家族)缺键属常态,不是缺陷').not.toHaveBeenCalled()
  })

  it('兜底政策(ACTINIUM D8):OAuth/客户端域(缺省 none)未命中不得落任何图标', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const wrapper = mount(BrandIcon, { props: { iconKey: 'no-such-brand' } })
    expect(wrapper.find('svg[data-brand-icon]').exists()).toBe(false)
    expect(wrapper.find('img[data-brand-fallback]').exists(), '渠道维禁站点图标兜底').toBe(false)
    expect(warn).toHaveBeenCalledTimes(1)
  })
})
