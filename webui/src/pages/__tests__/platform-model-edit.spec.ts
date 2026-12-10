import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import PlatformModelEditPage from '@/pages/console/PlatformModelEditPage.vue'
import { routingApi, virtualModelsApi } from '@/api'
import type { VirtualModelDto } from '@/api'
// ROENTGENIUM TG07:倍率策略三单源(payload 分档 / 档位缺省 / 切档联动)
import { multiplierPayload, tierMultiplierDefault, tierMultiplierSwitch } from '@/forms/platformModelForm'
import { virtualModelSchema } from '@/forms/schemas'

/**
 * NEXUS_V2 D3(REQ-03)契约:平台模型新增/编辑为独立专属页 ——
 * - 创建态缺省(策略 priority_weight / 三价 0 / 档位 normal),提交 createVirtualModel 后回列表;
 * - 编辑态经 virtualModel 快照回填,提交 updateVirtualModel 后回列表;
 * - COBALT_V1 D14(V355):档位选择器(普通/测试/免费);D12(V352):倍率第二价格轨退役。
 */

const h = vi.hoisted(() => ({
  push: vi.fn(),
  params: {} as Record<string, string>,
}))

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: h.push }),
  useRoute: () => ({ params: h.params }),
  RouterLink: { name: 'RouterLink', props: ['to'], template: '<a><slot /></a>' },
}))

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    virtualModelsApi: {
      ...original.virtualModelsApi,
      virtualModel: vi.fn(),
      createVirtualModel: vi.fn(),
      updateVirtualModel: vi.fn(),
    },
    // PRASEODYMIUM_V1 D10:策略挂靠腿 mock(编辑态保存路径消费)
    routingApi: {
      ...original.routingApi,
      setVmPolicy: vi.fn().mockResolvedValue(undefined),
    },
  }
})

function dto(): VirtualModelDto {
  return {
    id: 7,
    name: 'alpha',
    description: 'd',
    // WO-154 令⑤:真形 DTO 只有策略挂靠 id(旧 routing_strategy 列已退役)
    routing_policy_id: 3,
    input_price: 1.5,
    output_price: 2,
    cache_price: 0.5,
    // LAWRENCIUM_V1 D5:价格书 = 基准价 + 双倍率 + 有效价(计算值)
    sale_multiplier: 1.2,
    purchase_multiplier: 0.8,
    sale_multiplier_ppm: 1_200_000,
    purchase_multiplier_ppm: 800_000,
    sale_input_price: 1.8,
    sale_output_price: 2.4,
    sale_cache_price: 0.6,
    sale_cache_write_price: 0,
    sale_price_per_request: 0.24,
    purchase_input_price: 1.2,
    purchase_output_price: 1.6,
    purchase_cache_price: 0.4,
    purchase_price_per_request: 0.16,
    pricing_mode: 'per_token',
    price_per_request: 0.2,
    model_tier: 'normal',
    price_sync_locked: false,
    is_active: true,
    created_at: '2026-09-10T00:00:00Z',
  }
}

beforeEach(() => {
  setActivePinia(createPinia())
  h.push.mockClear()
  h.params = {}
  vi.mocked(virtualModelsApi.virtualModel).mockReset()
  vi.mocked(virtualModelsApi.createVirtualModel).mockReset()
  vi.mocked(virtualModelsApi.updateVirtualModel).mockReset()
})

async function mountPage() {
  const wrapper = mountInHost(PlatformModelEditPage, {
    global: {
      components: { RouterLink: { name: 'RouterLink', props: ['to'], template: '<a><slot /></a>' } },
    },
  })
  await flushPromises()
  return wrapper
}

describe('PlatformModelEditPage (NEXUS_V2 D3)', () => {
  it('create-defaults: 提交缺省三价/倍率并回列表', async () => {
    vi.mocked(virtualModelsApi.createVirtualModel).mockResolvedValue(dto())
    const wrapper = await mountPage()

    await wrapper.find('#vm-name').setValue('beta')
    await wrapper.find('form').trigger('submit')
    await flushPromises()

    expect(virtualModelsApi.createVirtualModel).toHaveBeenCalledWith({
      name: 'beta',
      description: '',
      // CADMIUM_V1 R8:整表单 PUT ⇒ 未声明恒发空串(清除语义),不留第二载体
      input_price: 0,
      output_price: 0,
      cache_price: 0,
      // LAWRENCIUM_V1 D5:双倍率随整表单提交(创建缺省 1×)
      sale_multiplier: 1,
      purchase_multiplier: 1,
      pricing_mode: 'per_token',
      price_per_request: 0,
      model_tier: 'normal',
      is_active: true,
      // YTTERBIUM_V1 D5(令⑤):同步锁随整表单提交(缺省 false)
      price_sync_locked: false,
      // WO-164 令④⑤:标签/模态与元数据锁随整表单提交
      tags: [],
      input_modalities: [],
      output_modalities: [],
      metadata_sync_locked: false,
    })
    expect(h.push).toHaveBeenCalledWith('/console/models/platform')
    wrapper.unmount()
  })

  it('edit-prefill: 编辑态快照回填并按原值提交', async () => {
    h.params = { id: '7' }
    vi.mocked(virtualModelsApi.virtualModel).mockResolvedValue(dto())
    vi.mocked(virtualModelsApi.updateVirtualModel).mockResolvedValue(dto())
    const wrapper = await mountPage()

    expect((wrapper.find('#vm-name').element as HTMLInputElement).value).toBe('alpha')
    expect((wrapper.find('#vm-input-price').element as HTMLInputElement).value).toBe('1.5')
    await wrapper.find('form').trigger('submit')
    await flushPromises()

    expect(virtualModelsApi.updateVirtualModel).toHaveBeenCalledWith(7, {
      name: 'alpha',
      description: 'd',
      // CADMIUM_V1 R8:整表单 PUT ⇒ 未声明恒发空串(清除语义),不留第二载体
      input_price: 1.5,
      output_price: 2,
      cache_price: 0.5,
      // LAWRENCIUM_V1 D5:编辑态按快照回填双倍率
      sale_multiplier: 1.2,
      purchase_multiplier: 0.8,
      pricing_mode: 'per_token',
      price_per_request: 0.2,
      model_tier: 'normal',
      is_active: true,
      // YTTERBIUM_V1 D5(令⑤):编辑态按快照回填(本例 false)
      price_sync_locked: false,
      tags: [],
      input_modalities: [],
      output_modalities: [],
      metadata_sync_locked: false,
    })
    // WO-154 令⑤(数据破坏回归):回填真挂靠后保存必须原样提交,不得解绑
    expect(routingApi.setVmPolicy).toHaveBeenCalledWith(7, 3)
    expect(h.push).toHaveBeenCalledWith('/console/models/platform')
    wrapper.unmount()
  })

  it('section-order-identity-first: 身份分区必须先于计价分区(CAESIUM D5 / 不变量 V49)', async () => {
    const wrapper = await mountPage()
    const html = wrapper.html()
    const at = (id: string) => html.indexOf(`id="${id}"`)
    // 判据 = DOM 序(取字段的**稳定 id**,不取标题文案 ⇒ 与语种无关)。
    // 旧形态把三价与倍率排在名称/描述之上 = 业主在填身份之前先被要求定价。
    expect(at('vm-name'), '基本信息分区控件必须在场').toBeGreaterThan(-1)
    expect(at('vm-input-price'), '计价分区控件必须在场').toBeGreaterThan(-1)
    expect(at('vm-name'), '身份必须先于价格').toBeLessThan(at('vm-input-price'))
    expect(at('vm-policy')).toBeLessThan(at('vm-input-price'))
    wrapper.unmount()
  })

  it('LAWRENCIUM_V1 D5: 双倍率输入在场且有效价预览可算', async () => {
    const wrapper = await mountPage()
    expect(wrapper.find('#vm-tier').exists(), '档位选择器必须在场(普通/测试/免费)').toBe(true)
    expect(wrapper.find('#vm-sale-multiplier').exists(), '出售倍率输入必须在场').toBe(true)
    expect(wrapper.find('#vm-purchase-multiplier').exists(), '收购倍率输入必须在场').toBe(true)
    expect(wrapper.find('[data-testid="price-book-preview"]').exists(), '有效价预览必须在场').toBe(true)
    wrapper.unmount()
  })

  // ── ROENTGENIUM TG07:免费/测试倍率策略 ──
  it('roentgenium-payload-defaults: 倍率空值语义分档(normal 1 / free·test 0;0 不被吞)', () => {
    expect(multiplierPayload(undefined, 'normal')).toBe(1)
    expect(multiplierPayload(undefined, 'test')).toBe(0)
    expect(multiplierPayload(undefined, 'free')).toBe(0)
    // `??` 口径:0 是显式值不是空值(禁 `||` 形吞零)
    expect(multiplierPayload(0, 'free')).toBe(0)
    expect(multiplierPayload(2.5, 'normal')).toBe(2.5)
    expect(tierMultiplierDefault('normal')).toBe(1)
    expect(tierMultiplierDefault('test')).toBe(0)
    expect(tierMultiplierDefault(undefined)).toBe(0)
  })

  it('roentgenium-tier-switch: 切 free 强制双 0;手输值跨档保留;缺省值随档替换', () => {
    // 切 free:无论现值,双倍率锁定 0
    expect(tierMultiplierSwitch('normal', 'free', 2.5, 1)).toEqual({ sale: 0, purchase: 0 })
    // 前档缺省值(未手输)⇒ 换新款省
    expect(tierMultiplierSwitch('normal', 'test', 1, 1)).toEqual({ sale: 0, purchase: 0 })
    expect(tierMultiplierSwitch('test', 'normal', 0, 0)).toEqual({ sale: 1, purchase: 1 })
    // 手输值保留(TG07:测试档倍率可随意)
    expect(tierMultiplierSwitch('normal', 'test', 2.5, 0.8)).toEqual({ sale: 2.5, purchase: 0.8 })
    // undefined = 空值 ⇒ 按新款省
    expect(tierMultiplierSwitch('free', 'normal', undefined, undefined)).toEqual({
      sale: 1,
      purchase: 1,
    })
  })

  it('roentgenium-schema-refine: 免费档倍率仅 0(表单层与后端 free_multiplier_must_be_zero 同源)', () => {
    const base = {
      name: 'm',
      pricing_mode: 'per_token',
      model_tier: 'free',
      is_active: true,
    } as const
    // free + 非 0 倍率 ⇒ 拒
    expect(
      virtualModelSchema.safeParse({ ...base, sale_multiplier: 0.5, purchase_multiplier: 0 }).success,
    ).toBe(false)
    expect(
      virtualModelSchema.safeParse({ ...base, sale_multiplier: 0, purchase_multiplier: 0.5 }).success,
    ).toBe(false)
    // free + 双 0 ⇒ 过(undefined 视作缺省 0)
    expect(
      virtualModelSchema.safeParse({ ...base, sale_multiplier: 0, purchase_multiplier: 0 }).success,
    ).toBe(true)
    expect(virtualModelSchema.safeParse(base).success).toBe(true)
    // normal + 任意倍率 ⇒ 过(档位倍率约束仅 free)
    expect(
      virtualModelSchema.safeParse({
        ...base,
        model_tier: 'normal',
        sale_multiplier: 3.5,
        purchase_multiplier: 2,
      }).success,
    ).toBe(true)
  })

  it('roentgenium-free-edit-lock: 编辑免费档 ⇒ 倍率输入禁用 + 锁定提示在场', async () => {
    h.params = { id: '7' }
    vi.mocked(virtualModelsApi.virtualModel).mockResolvedValue({
      ...dto(),
      model_tier: 'free',
      sale_multiplier: 0,
      purchase_multiplier: 0,
    })
    const wrapper = await mountPage()
    const sale = wrapper.find('#vm-sale-multiplier').element as HTMLInputElement
    const purchase = wrapper.find('#vm-purchase-multiplier').element as HTMLInputElement
    expect(sale.disabled, '免费档出售倍率必须禁用').toBe(true)
    expect(purchase.disabled, '免费档收购倍率必须禁用').toBe(true)
    expect(wrapper.find('[data-testid="free-multiplier-locked"]').exists(), '锁定提示必须在场').toBe(true)
    wrapper.unmount()
  })

  it('roentgenium-free-submit: 免费档提交 payload 倍率 0(免费由倍率实现,不改写价格)', async () => {
    h.params = { id: '7' }
    vi.mocked(virtualModelsApi.virtualModel).mockResolvedValue({
      ...dto(),
      model_tier: 'free',
      sale_multiplier: 0,
      purchase_multiplier: 0,
    })
    vi.mocked(virtualModelsApi.updateVirtualModel).mockResolvedValue(dto())
    const wrapper = await mountPage()
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    const call = vi.mocked(virtualModelsApi.updateVirtualModel).mock.calls[0]
    expect(call, 'updateVirtualModel 必须已调用').toBeDefined()
    const body = call![1]
    expect(body.model_tier).toBe('free')
    expect(body.sale_multiplier).toBe(0)
    expect(body.purchase_multiplier).toBe(0)
    // 价格自由设置:免费档不改写价格(基准价原样透传)
    expect(body.input_price).toBe(1.5)
    expect(body.output_price).toBe(2)
    wrapper.unmount()
  })
})
