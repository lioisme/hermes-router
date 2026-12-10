import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { BRAND_ASSETS } from '@/lib/brandAssets.gen'
import { POOL_KEYS } from '@/lib/poolKeys.gen'
import { SIDE_PAIRS, categoryOf, inPool, resolveBrandAssetKey } from '@/lib/brandSides'
import { APP_LOGO_URL } from '@/lib/brandIcons'
import ModelIcon from '@/components/app/ModelIcon.vue'
import DriverIcon from '@/components/app/DriverIcon.vue'

/**
 * NICKEL_V1 D5(第四十八次业主后令⑤)· 品牌素材双侧优先级(V338)。
 *
 * 三条判据:
 *  ① 配对表**逐条对账池内事实**:两侧键都在池内 ∧ 模型方分类 = Model ∧ 服务方 = Provider;
 *  ② 解析器两侧行为:分类已匹配 ⇒ 原键;不匹配但有配对 ⇒ 改指;**池内只有一侧 ⇒ 合法降级**
 *     回原键(不猜品牌);池外 ⇒ `undefined`(渲染层不渲染/落站点图标);
 *  ③ 组件级:模型图标 = 模型方优先(声明键 → 归侧)+ **服务方第二级**;提供商图标 = 服务方优先。
 */

/** 取渲染出的 sprite 键(`<use href="#key">`);未渲染 = undefined */
function renderedKey(wrapper: ReturnType<typeof mount>): string | undefined {
  const use = wrapper.find('use')
  return use.exists() ? use.attributes('href')?.replace('#', '') : undefined
}

describe('brandSides 配对表对账(NICKEL D5/V338)', () => {
  it('采集下限自证:配对表非空且池规模正常', () => {
    expect(SIDE_PAIRS.length, '配对表为空 ⇒ 判据空转').toBeGreaterThanOrEqual(10)
    expect(Object.keys(POOL_KEYS).length).toBeGreaterThan(300)
  })

  it('逐条:两侧键都在池内,且分类各归其侧', () => {
    for (const { model, provider } of SIDE_PAIRS) {
      expect(inPool(model), `模型方键 ${model} 不在池内`).toBe(true)
      expect(inPool(provider), `服务方键 ${provider} 不在池内`).toBe(true)
      expect(categoryOf(model), `${model} 必须是 Model 类(实测 ${categoryOf(model)})`).toBe('Model')
      expect(categoryOf(provider), `${provider} 必须是 Provider 类(实测 ${categoryOf(provider)})`).toBe('Provider')
    }
  })

  it('负控:分类不匹配的假配对会被本判据抓住', () => {
    // `kimi` 在池内是 Application 类(施工期实测剔除的第二候选)⇒ 若有人把它当模型方收进表,上一条必红
    expect(BRAND_ASSETS.kimi?.category).toBe('Application')
    expect(categoryOf('kimi')).not.toBe('Model')
  })
})

describe('resolveBrandAssetKey 双侧解析', () => {
  it('分类已匹配 ⇒ 原键(两侧各自)', () => {
    expect(resolveBrandAssetKey('claude', 'model')).toBe('claude')
    expect(resolveBrandAssetKey('anthropic', 'provider')).toBe('anthropic')
    expect(resolveBrandAssetKey('deepseek', 'model')).toBe('deepseek')
  })

  it('分类不匹配但有配对 ⇒ 改指对侧', () => {
    expect(resolveBrandAssetKey('anthropic', 'model'), '提供商键作模型图标 ⇒ 应改指 claude').toBe('claude')
    expect(resolveBrandAssetKey('gemini', 'provider'), '模型方键作提供商图标 ⇒ 应改指 google').toBe('google')
    expect(resolveBrandAssetKey('zhipu', 'model')).toBe('chatglm')
    expect(resolveBrandAssetKey('wenxin', 'provider')).toBe('baidu')
  })

  it('池内只有一侧素材 ⇒ 合法降级回原键(不猜品牌)', () => {
    expect(resolveBrandAssetKey('deepseek', 'provider'), 'deepseek 无 Provider 侧素材').toBe('deepseek')
    expect(resolveBrandAssetKey('minimax', 'provider')).toBe('minimax')
    expect(resolveBrandAssetKey('sensenova', 'provider')).toBe('sensenova')
    expect(resolveBrandAssetKey('openai', 'model'), 'openai 无通用模型方素材').toBe('openai')
    expect(resolveBrandAssetKey('kilocode', 'provider')).toBe('kilocode')
  })

  it('COBALT_V1 D5(令⑤):Application 类显式归服务方侧(驱动图标不靠隐式降级)', () => {
    // qoder/codebuddy/trae/kilocode 等在 lobe 是 Application 类;服务方侧**显式**接受
    for (const k of ['qoder', 'kilocode', 'trae', 'codebuddy']) {
      if (categoryOf(k) === 'Application') {
        expect(resolveBrandAssetKey(k, 'provider'), `${k} Application ⇒ 服务方侧显式归位`).toBe(k)
      }
    }
    // kimi 亦为 Application(池内事实):服务方侧显式接受,模型方不认 ⇒ 不越侧
    expect(BRAND_ASSETS.kimi?.category).toBe('Application')
    expect(resolveBrandAssetKey('kimi', 'provider')).toBe('kimi')
  })

  it('池外/空键 ⇒ undefined(渲染层不渲染或落站点图标)', () => {
    expect(resolveBrandAssetKey('no-such-brand', 'model')).toBeUndefined()
    expect(resolveBrandAssetKey('', 'provider')).toBeUndefined()
    expect(resolveBrandAssetKey(null, 'model')).toBeUndefined()
  })
})

describe('组件级双侧呈现(NICKEL D5)', () => {
  it('模型图标:模型方优先(声明归因键经归侧)', () => {
    // anthropic(Provider 类)→ 模型方 = claude(令⑤:模型方＞服务方)
    const w = mount(ModelIcon, { props: { modelVendorKey: 'anthropic' } })
    expect(renderedKey(w)).toBe('claude')
    w.unmount()
  })

  it('模型图标:服务方回退已退役(15D D08 单一呈现路径),两级皆不可达落站点图标', () => {
    // 15D D08:模型身份只经模型方单源;`providerKey` 不再被 ModelIcon 消费
    const w1 = mount(ModelIcon, { props: { name: 'no-such-model' } })
    expect(renderedKey(w1), '模型方不可达 ⇒ 站点图标兜底(唯一合法 fallback=site 域)').toBeUndefined()
    expect(w1.find('[data-brand-fallback]').exists(), '站点图标兜底必须在位').toBe(true)
    w1.unmount()
  })

  it('模型图标:哨兵键不作图标键(其它/未知 = 无身份)', () => {
    const w = mount(ModelIcon, { props: { modelVendorKey: 'other' } })
    expect(renderedKey(w)).toBeUndefined()
    expect(w.find('[data-brand-fallback]').exists()).toBe(true)
    w.unmount()
  })

  it('提供商图标:服务方优先(声明键经服务方归侧)', () => {
    const g = mount(DriverIcon, { props: { iconKey: 'gemini' } })
    expect(renderedKey(g), 'gemini(Model 类)⇒ 服务方素材 google').toBe('google')
    g.unmount()
    const d = mount(DriverIcon, { props: { iconKey: 'deepseek' } })
    expect(renderedKey(d), '池内仅模型方素材 ⇒ 合法降级保持').toBe('deepseek')
    d.unmount()
    const h = mount(DriverIcon, { props: { iconKey: 'huaweicloud' } })
    expect(renderedKey(h)).toBe('huaweicloud')
    h.unmount()
  })

  // ACTINIUM_V1 D8(第八十八次业主令②)改判:驱动维未声明/池外 ⇒ **本项目图标**
  // (与模型维同档)。旧口径「渠道厂商维不渲染」造成 23 家驱动里 4 家空壳。
  it('提供商图标:未声明/池外 ⇒ 本项目图标兜底(ACTINIUM D8)', () => {
    const w = mount(DriverIcon, { props: { iconKey: null } })
    expect(renderedKey(w)).toBeUndefined()
    const img = w.find('[data-brand-fallback]')
    expect(img.exists(), '驱动维必须落本项目图标').toBe(true)
    expect(img.attributes('data-brand-fallback')).toBe('project')
    expect(img.attributes('src')).toBe(APP_LOGO_URL)
    w.unmount()
  })
})
