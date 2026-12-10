import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import type { VirtualModelDto } from '@/api'
import { virtualModelsApi } from '@/api'
import { t } from '@/locales'

/**
 * CADMIUM_V1 R9b(AC-17 运营面):平台模型列表在「此刻可服务腿数 < 2」时显
 * 「failover 未生效」徽标 —— 单候选模型上分流策略与权重是死配置,让死配置对
 * 管理员可见。`routable_legs` 是列表面派生列:键缺失(旧形态/其他面)时
 * 必须不出提示(宁可缺省,不猜 0)。
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return { ...original, virtualModelsApi: { ...original.virtualModelsApi, virtualModels: vi.fn() } }
})

const mockPushes: string[] = []

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: (...a: string[]) => { mockPushes.push(...a) } }),
  useRoute: () => ({ params: {} }),
}))

function model(id: number, name: string, legs?: number): VirtualModelDto {
  return {
    id,
    name,
    description: '',
    routing_policy_id: null,
    input_price: 0,
    output_price: 0,
    cache_price: 0,
    sale_multiplier: 1,
    purchase_multiplier: 1,
    sale_multiplier_ppm: 1_000_000,
    purchase_multiplier_ppm: 1_000_000,
    sale_input_price: 0,
    sale_output_price: 0,
    sale_cache_price: 0,
    sale_cache_write_price: 0,
    sale_price_per_request: 0,
    purchase_input_price: 0,
    purchase_output_price: 0,
    purchase_cache_price: 0,
    purchase_price_per_request: 0,
    pricing_mode: 'per_token',
    price_per_request: 0,
    model_tier: 'normal',
    price_sync_locked: false,
      ...(legs === undefined ? {} : { routable_legs: legs }),
    is_active: true,
    created_at: '2026-09-10T00:00:00Z',
  }
}

async function mountWith(rows: VirtualModelDto[]) {
  setActivePinia(createPinia())
  vi.mocked(virtualModelsApi.virtualModels).mockResolvedValue({
    virtual_models: rows,
    total: rows.length,
    page: 1,
    page_size: 20,
  })
  const wrapper = mountInHost(await import('@/components/console/PlatformModelsPanel.vue').then(m => m.default), { attachTo: document.body })
  await vi.waitFor(() => expect(wrapper.html()).toContain(rows[0]!.name))
  return wrapper
}

describe('PlatformModelsPage 单腿 failover 提示 (CADMIUM_V1 R9b)', () => {
  it('failover-hint-shown-only-when-legs-below-two', async () => {
    const wrapper = await mountWith([
      model(1, 'vm-single', 1),
      model(2, 'vm-multi', 3),
    ])
    const html = wrapper.html()
    expect(html).toContain(t('virtualModels.failoverInactive'))
    // 多腿行不显(逐行判定,非整表一次)
    const badges = wrapper.findAll('table tbody tr').map(tr => tr.text())
    expect(badges[0]).toContain(t('virtualModels.failoverInactive'))
    expect(badges[1]).not.toContain(t('virtualModels.failoverInactive'))
    wrapper.unmount()
  })

  it('failover-hint-absent-when-key-missing-or-enough-legs', async () => {
    const wrapper = await mountWith([
      model(3, 'vm-legacy'), // 键缺失 = 非 listItem 面,不猜
      model(4, 'vm-zero', 0),
    ])
    const badges = wrapper.findAll('table tbody tr').map(tr => tr.text())
    expect(badges[0]).not.toContain(t('virtualModels.failoverInactive'))
    // 0 腿(此刻完全不可服务)同样属于「策略不生效」的呈现域
    expect(badges[1]).toContain(t('virtualModels.failoverInactive'))
    wrapper.unmount()
  })
})
