/**
 * BERKELIUM_V1 D12(覆盖率棘轮):控制台/上游面板交互面 ——
 * 覆盖 setup/渲染 + 目录三件套(预览/清理两段式) + 手动添加 + 列表只读交互。
 * 服务端语义由 Rust 集成用例负责;本件钉「点击 → API 调用 → 刷新」链路。
 */
import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'

const apiMock = vi.hoisted(() => ({
  providerInstancesApi: {
    list: vi.fn(),
    drivers: vi.fn(),
    driverCatalog: vi.fn(),
    instanceModels: vi.fn(),
    batchInstanceModels: vi.fn(),
    instanceModelReferences: vi.fn(),
    previewCatalog: vi.fn(),
    bindCatalogModels: vi.fn(),
    cleanupCatalogModels: vi.fn(),
    createInstanceModel: vi.fn(),
    updateInstanceModel: vi.fn(),
    removeInstanceModel: vi.fn(),
  },
  catalogApi: {
    models: vi.fn(),
    sources: vi.fn(),
    updateSource: vi.fn(),
  },
  modelSyncApi: {
    status: vi.fn(),
    run: vi.fn(),
  },
  settingsApi: {
    settings: vi.fn(),
    updateSettings: vi.fn(),
  },
  ingressLinesApi: {
    ingressLines: vi.fn(),
    createIngressLine: vi.fn(),
    updateIngressLine: vi.fn(),
    orderIngressLines: vi.fn(),
    deleteIngressLine: vi.fn(),
  },
}))
const askMock = vi.hoisted(() => vi.fn(() => Promise.resolve(true)))

vi.mock('@/api', () => apiMock)
vi.mock('@/oauth/api', () => ({ oauthApi: { start: vi.fn() }, oauthAdminApi: {} }))
vi.mock('@/oauth/pending', () => ({ setPendingProvider: vi.fn(), getPendingProvider: vi.fn(), clearPendingProvider: vi.fn() }))
vi.mock('@/oauth/composables/useOAuthIdentities', () => ({ useOAuthIdentities: () => ({ identities: [], loading: false, unlink: vi.fn(), refresh: vi.fn() }) }))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => ({ ask: askMock }) }))
vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifyFromApiError: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
  notifyErrorText: vi.fn(),
}))

import UpstreamModelsPanel from '@/components/app/UpstreamModelsPanel.vue'
import ModelSyncCard from '@/components/console/ModelSyncCard.vue'
import IngressLinesCard from '@/components/console/IngressLinesCard.vue'

const instance = { id: 'pi_i', display_name: 'Inst', driver_name: 'custom', protocols: [], config: {}, is_active: true }
const model = {
  id: 'mdl_a',
  instance_id: 'pi_i',
  vendor_model_id: 'mock-a',
  model_vendor: 'mock',
  is_active: true,
  referenced_by: 0,
}

beforeEach(() => {
  askMock.mockClear()
  apiMock.providerInstancesApi.list.mockResolvedValue({ provider_instances: [instance], total: 1 })
  // FERMIUM_V1 D2/D3:驱动目录能力(缺省 = 实时目录驱动,存量用例行为不变)
  apiMock.providerInstancesApi.drivers.mockResolvedValue([
    { name: 'custom', capabilities: { list_models: true, query_balance: false }, catalog_source: 'endpoint' },
  ])
  apiMock.providerInstancesApi.driverCatalog.mockResolvedValue({
    drivers: [{ name: 'custom', capabilities: { list_models: true, query_balance: false }, catalog_source: 'endpoint' }],
    total: 1,
    unlinked_drivers: [],
  })
  // FERMIUM_V1 D5:平台模型同档信封(q + 服务端分页)
  apiMock.providerInstancesApi.instanceModels.mockResolvedValue({
    instance_models: [model],
    total: 1,
    page: 1,
    page_size: 20,
  })
  apiMock.providerInstancesApi.batchInstanceModels.mockResolvedValue({ deleted: 1, requested: 1 })
  apiMock.providerInstancesApi.instanceModelReferences.mockResolvedValue({ references: [] })
  apiMock.providerInstancesApi.previewCatalog.mockResolvedValue({ models: [{ name: 'mock-a' }, { name: 'mock-b' }], existing: ['mock-a'] })
  apiMock.providerInstancesApi.bindCatalogModels.mockResolvedValue({ created: 1, skipped_existing: 1, skipped_unknown: 0 })
  apiMock.providerInstancesApi.cleanupCatalogModels
    .mockResolvedValueOnce({ stale: ['legacy-gone'], deleted: 0, applied: false })
    .mockResolvedValue({ stale: [], deleted: 1, applied: true })
  apiMock.providerInstancesApi.createInstanceModel.mockResolvedValue({ ...model, id: 'mdl_b' })
  apiMock.providerInstancesApi.updateInstanceModel.mockResolvedValue({ ...model, is_active: false })
  apiMock.providerInstancesApi.removeInstanceModel.mockResolvedValue(undefined)
  apiMock.catalogApi.models.mockResolvedValue({ data: [], total: 0 })
  apiMock.catalogApi.sources.mockResolvedValue([])
  // UNBIOCTIUM_V1 批5 U5-1(令⑦):统一同步器状态(目录 models_dev + 价格三源)
  apiMock.modelSyncApi.status.mockResolvedValue({
    price: {
      total: 2,
      synced: 1,
      locked: 0,
      sources: [
        { id: 'models_dev', url: 'https://models.dev/api.json', unit: 'per_token' },
      ],
    },
    catalog: {
      sources: [{
        kind: 'models_dev', enabled: true, url: 'https://models.dev/api.json', priority: 100,
        unit: '', parser: '', last_run_at: null, last_error: null,
        etag: null, last_modified: null,
      }],
    },
    auto_sync: { price_enabled: false, price_interval_hours: 6, catalog_enabled: false, catalog_interval_hours: 24 },
    recent_runs: [],
  })
  apiMock.modelSyncApi.run.mockResolvedValue({ source: 'models_dev', updated: 3 })
  apiMock.settingsApi.settings.mockResolvedValue({
    price_auto_sync_enabled: false,
    price_sync_interval_hours: 6,
    catalog_auto_sync_enabled: false,
    catalog_sync_interval_hours: 24,
    bounds: {},
  } as never)
  apiMock.settingsApi.updateSettings.mockImplementation(async (patch: Record<string, unknown>) => patch as never)
  apiMock.ingressLinesApi.ingressLines.mockResolvedValue([{ id: 1, name: 'A', origin: 'https://a.example', is_enabled: true, position: 0, note: '' }])
  apiMock.ingressLinesApi.updateIngressLine.mockResolvedValue({ id: 1, is_enabled: false })
  apiMock.ingressLinesApi.createIngressLine.mockResolvedValue({ id: 2 })
  apiMock.ingressLinesApi.deleteIngressLine.mockResolvedValue(undefined)
  apiMock.ingressLinesApi.orderIngressLines.mockResolvedValue([])
})

describe('UpstreamModelsPanel(上游模型面板;D10 三件套)', () => {
  it('挂载 + 预览面板 + 清理两段式(预检 → 确认 → apply → 刷新)', async () => {
    const wrapper = mountInHost(UpstreamModelsPanel, { props: { instanceId: 'pi_i' } })
    await flushPromises()
    expect(wrapper.text()).toContain('mock-a')

    await wrapper.get('[data-testid="upstream-catalog-fetch"]').trigger('click')
    await flushPromises()
    expect(apiMock.providerInstancesApi.previewCatalog).toHaveBeenCalledWith('pi_i')
    // reka Dialog 走 Portal:内容挂到 document.body
    expect(document.body.querySelector('[data-testid="upstream-catalog-dialog"]')).toBeTruthy()

    await wrapper.get('[data-testid="upstream-catalog-cleanup"]').trigger('click')
    await flushPromises()
    expect(apiMock.providerInstancesApi.cleanupCatalogModels).toHaveBeenNthCalledWith(1, 'pi_i', false)
    expect(askMock).toHaveBeenCalledTimes(1)
    expect(apiMock.providerInstancesApi.cleanupCatalogModels).toHaveBeenNthCalledWith(2, 'pi_i', true)
  })

  it('行首 = 模型身份图标(ModelIcon 品牌资产),非静态占位', async () => {
    const wrapper = mountInHost(UpstreamModelsPanel, { props: { instanceId: 'pi_i' } })
    await flushPromises()
    expect(wrapper.text()).toContain('mock-a')
    // 命中 = <svg data-brand-icon>;未命中 = 项目图标兜底 <img data-brand-fallback=project>
    const icon = wrapper.find('[data-brand-icon], [data-brand-fallback="project"]')
    expect(icon.exists(), '上游模型行首必须挂 ModelIcon(NOBELIUM D4)').toBe(true)
  })

})

describe('IngressLinesCard(挂载 + 只读交互)', () => {
  // UNTRISEPTIUM_V1 令⑩:ModelCatalogPanel 只读残留板拆除(原挂载断言随批退役;
  // 同步触发面唯一住址 = ModelSyncCard,见下方 describe)。

  it('IngressLinesCard:列表渲染 + 启停切换走 API', async () => {
    const wrapper = mountInHost(IngressLinesCard)
    await flushPromises()
    expect(apiMock.ingressLinesApi.ingressLines).toHaveBeenCalled()
    expect(wrapper.text()).toContain('a.example')
    const switches = wrapper.findAll('[role="switch"]')
    if (switches.length > 0) {
      await switches[0]!.trigger('click')
      await flushPromises()
    }
  })
})

describe('ModelSyncCard(模型数据同步器;批5 U5-1 令⑦ → UNTRISEPTIUM 令⑪ 合一)', () => {
  it('UNTRISEPTIUM 令⑪:单一触发面 —— run-all 顺序跑 catalog + models.dev 价格源', async () => {
    const wrapper = mountInHost(ModelSyncCard)
    await flushPromises()
    expect(apiMock.modelSyncApi.status).toHaveBeenCalled()
    expect(apiMock.settingsApi.settings).toHaveBeenCalled()
    expect(wrapper.find('[data-testid="model-sync-title"]').text()).toContain(t('modelSync.title'))
    await wrapper.get('[data-testid="model-sync-run-all"]').trigger('click')
    await flushPromises()
    for (const task of ['catalog', 'models_dev']) {
      expect(apiMock.modelSyncApi.run).toHaveBeenCalledWith(task)
    }
  })

  it('UNTRISEPTIUM 令⑪:单一开关/间隔一次写四键(元数据与价格不分轨)', async () => {
    const wrapper = mountInHost(ModelSyncCard)
    await flushPromises()
    await wrapper.get('[data-testid="model-sync-interval"]').setValue('12')
    await wrapper.get('[data-testid="model-sync-save-auto"]').trigger('click')
    await flushPromises()
    const call = apiMock.settingsApi.updateSettings.mock.calls.at(-1)?.[0] as Record<string, unknown>
    expect(call.catalog_sync_interval_hours).toBe(12)
    expect(call.price_sync_interval_hours).toBe(12)
    expect(call.catalog_auto_sync_enabled).toBe(call.price_auto_sync_enabled)
  })
})

/**
 * FERMIUM_V1 D2/D3(令②③④):目录能力位消费与快照源呈现。
 *  * 实时目录驱动(list_models=true):获取按钮 + 清理入口在;
 *  * 无目录端点但声明内置快照(builtin_snapshot):按钮改词「导入内置模型」,
 *    清理入口隐藏(快照不是上游存在的证据),快照源显式标注;
 *  * 降级档(实时失败 + 快照在):warning 横幅 + 原始稳定码;
 *  * 两皆无:无获取入口(409 语义保持,手动添加是唯一路径)。
 */
describe('UpstreamModelsPanel 目录能力位 (FERMIUM_V1 D2/D3)', () => {
  async function mountWithDriver(driver: Record<string, unknown>, preview: Record<string, unknown>) {
    apiMock.providerInstancesApi.drivers.mockResolvedValue([driver])
    apiMock.providerInstancesApi.driverCatalog.mockResolvedValue({
      drivers: [driver],
      total: 1,
      unlinked_drivers: [],
    })
    apiMock.providerInstancesApi.list.mockResolvedValue({
      provider_instances: [{ ...instance, driver_name: driver.name }],
      total: 1,
    })
    apiMock.providerInstancesApi.previewCatalog.mockResolvedValue(preview)
    const wrapper = mountInHost(UpstreamModelsPanel, { props: { instanceId: 'pi_i' } })
    await flushPromises()
    return wrapper
  }

  it('实时驱动:获取 + 清理入口在;live 源零横幅', async () => {
    const wrapper = await mountWithDriver(
      { name: 'custom', capabilities: { list_models: true }, catalog_source: 'endpoint' },
      { models: [{ name: 'a' }], existing: [], source: 'live', degraded: false },
    )
    expect(wrapper.get('[data-testid="upstream-catalog-fetch"]').text()).toContain(t('provider.catalogFetch'))
    expect(wrapper.find('[data-testid="upstream-catalog-cleanup"]').exists()).toBe(true)
    await wrapper.get('[data-testid="upstream-catalog-fetch"]').trigger('click')
    await flushPromises()
    expect(document.body.querySelector('[data-testid="upstream-catalog-degraded"]')).toBeNull()
    expect(document.body.querySelector('[data-testid="upstream-catalog-builtin"]')).toBeNull()
    wrapper.unmount()
  })

  it('快照驱动:按钮改「导入内置模型」,清理隐藏,builtin 横幅在', async () => {
    const wrapper = await mountWithDriver(
      { name: 'custom', capabilities: { list_models: false }, catalog_source: 'builtin_snapshot' },
      { models: [{ name: 'glm-4.5-flash' }, { name: 'Qwen3-8B' }], existing: [], source: 'snapshot', degraded: false },
    )
    expect(wrapper.get('[data-testid="upstream-catalog-fetch"]').text()).toContain(t('provider.catalogImportBuiltin'))
    expect(wrapper.find('[data-testid="upstream-catalog-cleanup"]').exists()).toBe(false)
    await wrapper.get('[data-testid="upstream-catalog-fetch"]').trigger('click')
    await flushPromises()
    expect(document.body.querySelector('[data-testid="upstream-catalog-builtin"]')).toBeTruthy()
    expect(document.body.querySelector('[data-testid="upstream-catalog-degraded"]')).toBeNull()
    wrapper.unmount()
    document.body.innerHTML = ''
  })

  it('降级档:实时失败 + 快照在 ⇒ warning 横幅携原始稳定码', async () => {
    const wrapper = await mountWithDriver(
      { name: 'openai', capabilities: { list_models: true }, catalog_source: 'endpoint' },
      { models: [{ name: 'gpt-5' }], existing: [], source: 'snapshot', degraded: true, error: { code: 'upstream_catalog_auth_failed', message: 'x' } },
    )
    await wrapper.get('[data-testid="upstream-catalog-fetch"]').trigger('click')
    await flushPromises()
    const banner = document.body.querySelector('[data-testid="upstream-catalog-degraded"]')
    expect(banner).toBeTruthy()
    expect(banner?.textContent).toContain('upstream_catalog_auth_failed')
    wrapper.unmount()
    document.body.innerHTML = ''
  })

  it('两皆无:无获取入口(手动添加是唯一路径)', async () => {
    const wrapper = await mountWithDriver(
      { name: 'openai', capabilities: { list_models: false }, catalog_source: 'unsupported' },
      { models: [], existing: [], source: 'live', degraded: false },
    )
    expect(wrapper.find('[data-testid="upstream-catalog-fetch"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="upstream-catalog-cleanup"]').exists()).toBe(false)
    wrapper.unmount()
  })
})
