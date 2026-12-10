/**
 * BERKELIUM_V1 D12(覆盖率棘轮):平台实例资源域全方法契约 ——
 * 钉「路径 + 方法 + 载荷形态 + 封套解包/布尔归一」;服务端语义由 Rust 集成测试负责。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'

const httpMock = vi.hoisted(() => ({
  get: vi.fn(),
  post: vi.fn(),
  put: vi.fn(),
  patch: vi.fn(),
  delete: vi.fn(),
}))

vi.mock('@/api/http', () => ({ http: httpMock }))

import { providerInstancesApi } from '../provider-instances'

const ok = (data: unknown = {}) => Promise.resolve({ data })

beforeEach(() => {
  for (const fn of Object.values(httpMock)) fn.mockReset()
  httpMock.get.mockImplementation((url: string) => {
    if (/\/admin\/provider-drivers$/.test(url)) return ok({ drivers: [{ name: 'custom' }] })
    if (/\/admin\/provider-instances\?/.test(url)) {
      return ok({
        provider_instances: [{
          id: 'pi_i',
          protocols: ['openai-completions'],
          config: { a: 1 },
          is_active: 1,
          is_public: 0,
          endpoints: [{ id: 2, is_active: 1, built_in: 0 }],
        }],
      })
    }
    if (/\/admin\/provider-instances\/pi_i$/.test(url)) {
      return ok({ provider_instance: { id: 'pi_i', protocols: undefined, config: undefined, is_active: true } })
    }
    if (/\/admin\/provider-instances\/pi_i\/endpoints$/.test(url)) {
      return ok({ endpoints: [{ id: 2, is_active: 0, built_in: 1 }] })
    }
    if (/\/catalog\/preview$/.test(url)) {
      return ok({ models: [{ name: 'mock-a' }], existing: ['mock-b'] })
    }
    if (/\/admin\/provider-instances\/pi_i\/credentials$/.test(url)) {
      return ok({ provider_credentials: [{ id: 'crd_c', is_active: 1 }] })
    }
    // FERMIUM_V1 D5:引用查看先于通用实例模型匹配(路径更具体);信封带分页域
    if (/\/admin\/instance-models\/mdl_\w+\/references/.test(url)) {
      return ok({ references: [{ virtual_model_id: 9, virtual_model_name: 'vm' }] })
    }
    if (/\/admin\/instance-models/.test(url)) {
      return ok({ instance_models: [{ id: 'mdl_m', is_active: true }], total: 3, page: 1, page_size: 20 })
    }
    if (/\/v1\/provider-instances\/pi_i\/credentials$/.test(url)) {
      return ok({ provider_credentials: [{ id: 'crd_c', is_active: 1 }] })
    }
    if (/\/v1\/provider-credentials(\?|$)/.test(url)) {
      return ok({ provider_credentials: [{ id: 'crd_c', is_active: 1 }] })
    }
    if (/\/admin\/provider-credentials(\?|$)/.test(url)) {
      return ok({ provider_credentials: [{ id: 'crd_c', is_active: 1 }] })
    }
    if (/\/v1\/provider-instances$/.test(url)) return ok({ provider_instances: [{ id: 'pi_i' }] })
    if (/\/v1\/provider-instances\/pi_i$/.test(url)) return ok({ provider_instance: { id: 'pi_i' } })
    if (/\/v1\/provider-credentials\/crd_x$/.test(url)) {
      return ok({ provider_credential: { id: 'crd_x', is_active: 1 } })
    }
    if (/admin\/provider-credentials\/crd_x\/metrics/.test(url)) return ok({ credential_id: 'crd_x', metrics: [] })
    if (/\/v1\/provider-credentials\/crd_x\/metrics/.test(url)) return ok({ metrics: [] })
    if (/\/v1\/provider-credentials\/metrics/.test(url)) return ok({ metrics: [] })
    if (/\/oauth-providers$/.test(url)) return ok({ providers: [] })
    return ok({})
  })
  httpMock.post.mockImplementation((url: string) => {
    if (/\/admin\/provider-instances$/.test(url)) return ok({ provider_instance: { id: 'pi_new' } })
    if (/\/provider-instances\/pi_i\/models$/.test(url)) return ok({ instance_model: { id: 'mdl_m', is_active: true } })
    if (url.includes('/catalog/bind')) return ok({ created: 2, skipped_existing: 1, skipped_unknown: 0 })
    if (url.includes('/catalog/cleanup')) return ok({ stale: ['gone'], deletable: 1, referenced: [], deleted: 1, applied: true })
    if (/\/catalog$/.test(url)) return ok({ fetched: 3, created: 3, updated: 0 })
    // CALIFORNIUM_V1 D2(CF-05/06):批量 + 平台凭据创建
    if (/\/admin\/instance-models\/batch$/.test(url)) return ok({ updated: 2, requested: 2, deleted: 1, routes_removed: 0, skipped_referenced: [] })
    if (/\/admin\/provider-instances\/pi_i\/credentials$/.test(url)) {
      return ok({ provider_credential: { id: 'crd_c' } })
    }
    if (/provider-credentials\/[\w-]+\/validate$/.test(url)) return ok({ valid: true, validated_at: 1 })
    if (/\/probe$/.test(url)) return ok({ ok: true, latency_ms: 12 })
    if (url.includes('/credentials/crd_c/reveal')) return ok({ provider_credential: { id: 'crd_c', secret: 'sk', key_hint: 'sk…' } })
    if (/provider-credentials\/crd_x\/reveal$/.test(url)) return ok({ provider_credential: { id: 'crd_x', secret: 'sk', key_hint: 'sk…' } })
    if (url.includes('/provider-credentials/crd_c/reveal')) return ok({ provider_credential: { id: 'crd_c', secret: 'sk', key_hint: 'sk…' } })
    if (url.includes('/validate')) return ok({ valid: true })
    if (url.includes('/oauth/start')) return ok({ flow_id: 'f1', authorize_url: 'https://x' })
    if (url.includes('/oauth/complete')) return ok({ flow_id: 'f1', status: 'done' })
    if (url.includes('/oauth/refresh')) return ok({})
    return ok({ provider_credential: { id: 'crd_x', is_active: true } })
  })
  httpMock.patch.mockImplementation(() => ok({ provider_instance: { id: 'pi_i' }, instance_model: { id: 'mdl_m', is_active: false } }))
  httpMock.delete.mockImplementation(() => ok({ deleted: true, routes_removed: 0 }))
})

describe('providerInstancesApi(实例/模型/凭证/上游 OAuth)', () => {
  it('实例读面:列表/详情/接入点 + 布尔与缺省归一', async () => {
    const list = await providerInstancesApi.list(1, 20)
    expect(list.provider_instances[0]!.is_active).toBe(true)
    expect(list.provider_instances[0]!.is_public).toBe(false)
    expect(list.provider_instances[0]!.endpoints?.[0]!.built_in).toBe(false)
    const one = await providerInstancesApi.get('pi_i')
    expect(one.protocols).toEqual([])
    expect(one.config).toEqual({})
    const endpoints = await providerInstancesApi.endpoints('pi_i')
    expect(endpoints[0]!.is_active).toBe(false)
    expect(endpoints[0]!.built_in).toBe(true)
  })

  it('实例写面:创建/更新/删除(force 查询位)', async () => {
    await providerInstancesApi.create({ display_name: 'X', driver_name: 'custom' })
    expect(httpMock.post).toHaveBeenCalledWith('/api/v1/admin/provider-instances', { display_name: 'X', driver_name: 'custom' })
    await providerInstancesApi.update('pi_i', { display_name: 'Y' })
    expect(httpMock.patch).toHaveBeenCalledWith('/api/v1/admin/provider-instances/pi_i', { display_name: 'Y' })
    const gone = await providerInstancesApi.remove('pi_i', true)
    expect(httpMock.delete).toHaveBeenCalledWith('/api/v1/admin/provider-instances/pi_i?force=true')
    expect(gone.deleted).toBe(true)
  })

  it('探测:实例级与接入点级', async () => {
    expect((await providerInstancesApi.probe('pi_i')).ok).toBe(true)
    expect((await providerInstancesApi.probeEndpoint('pi_i', 2)).latency_ms).toBe(12)
  })

  it('目录四件套:全量导入/预览/勾选添加/清理(BERKELIUM D10)', async () => {
    expect((await providerInstancesApi.catalog('pi_i')).created).toBe(3)
    const preview = await providerInstancesApi.previewCatalog('pi_i')
    expect(preview.existing).toEqual(['mock-b'])
    const bound = await providerInstancesApi.bindCatalogModels('pi_i', ['mock-a', 'mock-b'])
    expect(httpMock.post).toHaveBeenCalledWith('/api/v1/admin/provider-instances/pi_i/catalog/bind', { vendor_model_ids: ['mock-a', 'mock-b'] })
    expect(bound.created).toBe(2)
    const cleaned = await providerInstancesApi.cleanupCatalogModels('pi_i', true)
    expect(httpMock.post).toHaveBeenCalledWith('/api/v1/admin/provider-instances/pi_i/catalog/cleanup', { apply: true })
    expect(cleaned.deleted).toBe(1)
  })

  it('实例模型批面:批量启停/改价 + 编辑扩展 + 平台凭据创建 + admin 验证/指标(CALIFORNIUM D2)', async () => {
    // 批量启停(set-based 单事务;E340)
    expect(await providerInstancesApi.batchInstanceModels({ action: 'set_active', ids: ['mdl_a', 'mdl_b', 'mdl_a'], is_active: false }))
      .toEqual({ updated: 2, requested: 2, deleted: 1, routes_removed: 0, skipped_referenced: [] })
    // 去重/限幅在服务端(单事务 set-based);客户端原样透传
    expect(httpMock.post).toHaveBeenCalledWith('/api/v1/admin/instance-models/batch', { action: 'set_active', ids: ['mdl_a', 'mdl_b', 'mdl_a'], is_active: false })
    // NOBELIUM D3:上游模型零参数 —— 编辑面只剩启停
    await providerInstancesApi.updateInstanceModel('mdl_m', { is_active: false })
    expect(httpMock.patch).toHaveBeenCalledWith('/api/v1/admin/instance-models/mdl_m', { is_active: false })
    // 管理员代提交凭据(E343)
    const created = await providerInstancesApi.adminCreateInstanceCredential('pi_i', { api_key: 'sk-x', label: 'platform' })
    expect(httpMock.post).toHaveBeenCalledWith('/api/v1/admin/provider-instances/pi_i/credentials', { api_key: 'sk-x', label: 'platform' })
    expect(created.provider_credential.id).toBe('crd_c')
    // admin validate(E341)
    expect((await providerInstancesApi.adminValidateCredential('crd_x')).valid).toBe(true)
    expect(httpMock.post).toHaveBeenCalledWith('/api/v1/admin/provider-credentials/crd_x/validate')
    // 改名/轮换(E301 扩面)
    await providerInstancesApi.adminUpdateCredential('crd_x', { label: 'L', secret: 'sk-new' })
    expect(httpMock.patch).toHaveBeenCalledWith('/api/v1/admin/provider-credentials/crd_x', { label: 'L', secret: 'sk-new' })
  })

  it('实例模型:读(信封)/建/改/删/批量删/引用查看', async () => {
    // FERMIUM_V1 D5:信封回传(q + 服务端分页);旧数组形态退役
    expect((await providerInstancesApi.instanceModels('pi_i')).instance_models[0]!.is_active).toBe(true)
    expect((await providerInstancesApi.instanceModels(undefined, { page: 2, page_size: 20, q: 'm' })).total).toBe(3)
    const created = await providerInstancesApi.createInstanceModel('pi_i', { vendor_model_id: 'm' })
    expect(created.is_active).toBe(true)
    await providerInstancesApi.updateInstanceModel('mdl_m', { is_active: false })
    await providerInstancesApi.removeInstanceModel('mdl_m')
    expect(httpMock.delete).toHaveBeenCalledWith('/api/v1/admin/instance-models/mdl_m')
    expect((await providerInstancesApi.batchInstanceModels({ action: 'delete', ids: ['mdl_m'] })).deleted).toBe(1)
    expect((await providerInstancesApi.instanceModelReferences('mdl_m')).references[0]!.virtual_model_name).toBe('vm')
  })

  it('管理面凭证:列表/实例态/启停/回看', async () => {
    expect((await providerInstancesApi.allCredentialsPaged({ instance_uid: 'pi_i', page: 1, page_size: 20 })).provider_credentials[0]!.is_active).toBe(true)
    await providerInstancesApi.adminSetCredential('crd_c', false)
    expect(httpMock.patch).toHaveBeenCalledWith('/api/v1/admin/provider-credentials/crd_c', { is_active: false })
    expect((await providerInstancesApi.adminRevealCredential('crd_c')).secret).toBe('sk')
  })

  it('用户面:实例目录/我的凭证/提交(幂等头)/状态/回看/指标', async () => {
    // UNBIHEXIUM_V1 D5:用户面 = ProviderInstanceUserView 专属镜像(ACTINIUM D9
    // 边界类型化)—— 平台 config 不在用户面出口(亦不在本归一器)。
    const uv = (await providerInstancesApi.userInstances())[0]!
    expect(uv.id).toBe('pi_i')
    expect(uv.protocols).toEqual([])
    expect('config' in uv).toBe(false)
    expect((await providerInstancesApi.myCredentialsPaged(1, 20)).provider_credentials[0]!.is_active).toBe(true)
    expect((await providerInstancesApi.myCredentials('pi_i'))[0]!.id).toBe('crd_c')
    await providerInstancesApi.submitCredential('pi_i', { api_key: 'k' }, 'idem-1')
    expect(httpMock.post).toHaveBeenCalledWith(
      '/api/v1/provider-instances/pi_i/credentials',
      { api_key: 'k' },
      { headers: { 'Idempotency-Key': 'idem-1' } },
    )
    expect((await providerInstancesApi.credential('crd_x')).id).toBe('crd_x')
    await providerInstancesApi.updateCredential('crd_x', { label: 'L' })
    await providerInstancesApi.removeCredential('crd_x')
    expect((await providerInstancesApi.validateCredential('crd_x')).valid).toBe(true)
    expect((await providerInstancesApi.revealCredential('crd_x')).secret).toBe('sk')
    expect(await providerInstancesApi.credentialMetrics('crd_x', 1, 2)).toEqual({ metrics: [] })
  })

  it('上游 OAuth:两前缀 + 三起手 + 完成/刷新', async () => {
    expect((await providerInstancesApi.oauthProviders('pi_i', true)).providers).toEqual([])
    expect((await providerInstancesApi.oauthProviders('pi_i')).providers).toEqual([])
    const flow = await providerInstancesApi.oauthStart('pi_i', 'mock', true)
    expect(flow.flow_id).toBe('f1')
    await providerInstancesApi.oauthStartQr('pi_i', 'mock')
    await providerInstancesApi.oauthStartSms('pi_i', 'mock', '13800000000', true)
    expect(httpMock.post).toHaveBeenCalledWith(
      '/api/v1/admin/provider-instances/pi_i/oauth/start-sms',
      { provider_id: 'mock', phone: '13800000000' },
    )
    await providerInstancesApi.oauthComplete('pi_i', { flow_id: 'f1' }, true)
    await providerInstancesApi.oauthRefresh('crd_c', true)
    expect(httpMock.post).toHaveBeenCalledWith('/api/v1/admin/provider-credentials/crd_c/oauth/refresh')
  })
})
