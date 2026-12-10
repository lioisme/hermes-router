/**
 * UNBIQUADIUM_V1 D1(WO-122 令⑤):O-84 第 4 例回归 —— 分流规则**有数据**时表格必须
 * 渲染。缺陷形态 = BatchToolbar 携 `v-if="routes.length > 0"` 插入 loading/Empty/
 * else 条件链中间,夺配后续 `v-else`(同族已修三例:ApiKeysPage/MailSendersCard/
 * AnnouncementsAdminPage);挂载面回归,防第 5 例。
 */
import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'

const apiMock = vi.hoisted(() => ({
  virtualModelsApi: {
    routes: vi.fn(),
    virtualModel: vi.fn(),
  },
  providerInstancesApi: {
    list: vi.fn(),
  },
  mergeToggleSnapshot: vi.fn((_snapshot: unknown, value: unknown) => value),
}))

vi.mock('@/api', () => apiMock)
vi.mock('@/oauth/api', () => ({ oauthApi: { start: vi.fn() }, oauthAdminApi: {} }))
vi.mock('@/oauth/pending', () => ({ setPendingProvider: vi.fn(), getPendingProvider: vi.fn(), clearPendingProvider: vi.fn() }))
vi.mock('@/oauth/composables/useOAuthIdentities', () => ({ useOAuthIdentities: () => ({ identities: [], loading: false, unlink: vi.fn(), refresh: vi.fn() }) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { id: '1' }, query: {}, path: '/console/models/1', fullPath: '/console/models/1' }),
  useRouter: () => ({ push: vi.fn(), replace: vi.fn(), back: vi.fn() }),
  RouterLink: { template: '<a><slot /></a>' },
}))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => ({ ask: vi.fn(() => Promise.resolve(true)) }) }))
vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
  notifyErrorText: vi.fn(),
}))

import PlatformModelDetailPage from '@/pages/console/PlatformModelDetailPage.vue'
import { t } from '@/locales'
import type { RouteDto, VirtualModelDto } from '@/api'

const routeRow: RouteDto = {
  id: 7,
  virtual_model_id: 1,
  physical_model_id: 'mdl_route-1',
  weight: 100,
  priority: 1,
  is_active: true,
  channel_id: 3,
  vendor_model_id: 'glm-5.2',
  channel_slug: 'zcode',
  physical_model_is_active: true,
  channel_is_active: true,
}

const modelRow: VirtualModelDto = {
  id: 1,
  name: 'gpt-6.1-sol',
  description: '',
  routing_policy_id: null,
  input_price: 0,
  output_price: 0,
  cache_price: 0,
  sale_multiplier: 1,
  purchase_multiplier: 1,
  sale_multiplier_ppm: 0,
  purchase_multiplier_ppm: 0,
  sale_input_price: 0,
  sale_output_price: 0,
  sale_cache_price: 0,
  sale_price_per_request: 0,
  purchase_input_price: 0,
  purchase_output_price: 0,
  purchase_cache_price: 0,
  purchase_price_per_request: 0,
  pricing_mode: 'per_token',
  price_per_request: 0,
  model_tier: 'normal',
  price_sync_locked: false,
  is_active: true,
  created_at: '2026-11-11T00:00:00Z',
}

beforeEach(() => {
  apiMock.virtualModelsApi.routes.mockResolvedValue([routeRow])
  apiMock.virtualModelsApi.virtualModel.mockResolvedValue(modelRow)
  apiMock.providerInstancesApi.list.mockResolvedValue({ provider_instances: [], total: 0 })
})

describe('PlatformModelDetailPage 分流规则表(O-84 回归)', () => {
  // PageHeader 经路由插件全局注册 RouterLink;挂载面无插件 ⇒ stub。
  function mount() {
    return mountInHost(PlatformModelDetailPage, {
      global: { stubs: { RouterLink: { template: '<a><slot /></a>' } } },
    })
  }

  it('有数据时工具条与表格行渲染(v-else 未被夺配)', async () => {
    const w = mount()
    await flushPromises()
    const rows = w.findAll('tbody tr')
    expect(rows.length).toBe(1)
    expect(w.text()).toContain('glm-5.2')
  })

  it('shows the aggregate capacity returned by the model detail API', async () => {
    apiMock.virtualModelsApi.virtualModel.mockResolvedValue({ ...modelRow, capacity_limit: 17 })
    const w = mount()
    await flushPromises()
    expect(w.get('[data-testid="model-capacity-limit"]').text()).toBe('17')
  })

  it('shows unlimited for the API zero sentinel', async () => {
    apiMock.virtualModelsApi.virtualModel.mockResolvedValue({ ...modelRow, capacity_limit: 0 })
    const w = mount()
    await flushPromises()
    expect(w.get('[data-testid="model-capacity-limit"]').text()).toBe(t('virtualModels.capacityUnlimited'))
  })

  it('无数据时空态呈现,表格不重复渲染', async () => {
    apiMock.virtualModelsApi.routes.mockResolvedValue([])
    const w = mount()
    await flushPromises()
    expect(w.findAll('tbody tr').length).toBe(0)
    expect(w.text()).toContain(t('virtualModels.routeEmpty'))
  })
})
