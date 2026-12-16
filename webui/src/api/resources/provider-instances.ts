/**
 * RADON_V1 资源域:平台实例 / 实例模型 / 用户凭证 / 逐凭证指标 / 上游 OAuth。
 *
 * 语义:实例由平台创建;用户在实例下提交 N 条凭据;映射唯一写权在管理端。
 */
import { http } from '../http'
import { qs } from '../lib/request'
import type {
  AdminCredentialUpdateResult,
  AdminCredentialBalanceEnvelope,
  ChannelBalanceDto,
  ClaimQuotaDto,
  ClaimCaptchaConfigDto,
  CredentialMetricsEnvelope,
  CredentialValidateEnvelope,
  InstanceModelBatchResult,
  InstanceModelReferencesEnvelope,
  MyCredentialBatchResult,
  OAuthFlowEnvelope,
  ProviderOAuthProvidersEnvelope,
  ProviderCredential,
  ProviderCredentialEnvelope,
  ProviderCredentialSecretEnvelope,
  ProviderCredentialsEnvelope,
  ProviderDriver,
  ProviderDriversEnvelope,
  ProviderInstance,
  ProviderInstanceEnvelope,
  ProviderInstanceModel,
  ProviderInstanceModelEnvelope,
  ProviderInstanceUserView,
  ProviderCatalogPreviewDto,
  CatalogBindResultDto,
  CatalogCleanupResultDto,
  ProviderInstanceModelsEnvelope,
  ProviderInstancesEnvelope,
  ProviderEndpoint,
  ProviderEndpointInput,
  ProviderEndpointsEnvelope,
} from '../types'
import type { ProtocolName } from '@/lib/domain/callFacts'

function endpointBody(raw: unknown): ProviderEndpoint {
  const row = raw as Record<string, unknown>
  return {
    ...(row as unknown as ProviderEndpoint),
    protocols: (row.protocols as ProtocolName[] | undefined) ?? [],
    is_active: row.is_active === true || row.is_active === 1,
    built_in: row.built_in === true || row.built_in === 1,
  }
}

function instanceBody(raw: unknown): ProviderInstance {
  const row = raw as Record<string, unknown>
  return {
    ...(row as unknown as ProviderInstance),
    protocols: (row.protocols as ProtocolName[] | undefined) ?? [],
    config: (row.config as Record<string, unknown> | undefined) ?? {},
    is_active: row.is_active === true || row.is_active === 1,
    is_public: row.is_public === undefined
      ? undefined
      : row.is_public === true || row.is_public === 1,
    endpoints: Array.isArray(row.endpoints) ? row.endpoints.map(endpointBody) : undefined,
  }
}

/** UNBIHEXIUM_V1 D5(业主令⑥):用户面行归一(独立镜像 `ProviderInstanceUserView`,
 *  选择器字段子集;与管理面 full DTO 分型,防「合并接口掩盖出口缺列」)。 */
function userInstanceBody(raw: unknown): ProviderInstanceUserView {
  const row = raw as Record<string, unknown>
  return {
    ...(row as unknown as ProviderInstanceUserView),
    protocols: (row.protocols as ProtocolName[] | undefined) ?? [],
    is_active: row.is_active === true || row.is_active === 1,
    is_public: row.is_public === undefined ? undefined : row.is_public === true || row.is_public === 1,
  }
}

function modelBody(raw: unknown): ProviderInstanceModel {
  const row = raw as Record<string, unknown>
  return {
    ...(row as unknown as ProviderInstanceModel),
    is_active: row.is_active === true || row.is_active === 1,
  }
}

function credentialBody(raw: unknown): ProviderCredential {
  const row = raw as Record<string, unknown>
  return {
    ...(row as unknown as ProviderCredential),
    is_active: row.is_active === true || row.is_active === 1,
  }
}

export const providerInstancesApi = {
  async drivers(): Promise<ProviderDriver[]> {
    const { data } = await http.get<ProviderDriversEnvelope>('/api/v1/admin/provider-drivers')
    return data.drivers
  },
  /** T9:目录 + 未链接驱动(目录刷新与部署诊断的唯一入口) */
  async driverCatalog(): Promise<ProviderDriversEnvelope> {
    const { data } = await http.get<ProviderDriversEnvelope>('/api/v1/admin/provider-drivers')
    return data
  },
  async list(page = 1, pageSize = 50, driver?: string): Promise<ProviderInstancesEnvelope> {
    const { data } = await http.get<ProviderInstancesEnvelope>(
      `/api/v1/admin/provider-instances${qs({ page, page_size: pageSize, driver: driver || undefined })}`,
    )
    return { ...data, provider_instances: data.provider_instances.map(instanceBody) }
  },
  async get(id: string): Promise<ProviderInstance> {
    const { data } = await http.get<ProviderInstanceEnvelope>(`/api/v1/admin/provider-instances/${id}`)
    return instanceBody(data.provider_instance)
  },
  async create(body: {
    display_name: string
    /** 令⑥:业务 ID(路由/映射命名空间;缺省 = 服务端按显示名派生,仅兼容旧调用) */
    id?: string
    driver_name: string
    /** ACTINIUM_V1 D3:接入点集合(缺省 ⇒ 服务端按驱动声明种入内置接入点) */
    endpoints?: ProviderEndpointInput[]
    /** 兼容位(仅单条录入;有 endpoints ⇒ 忽略) */
    base_url?: string
    protocols?: string[]
    config?: Record<string, unknown>
    is_active?: boolean
    is_public?: boolean
  }): Promise<ProviderInstance> {
    const { data } = await http.post<ProviderInstanceEnvelope>('/api/v1/admin/provider-instances', body)
    return instanceBody(data.provider_instance)
  },
  /**
   * ACTINIUM_V1 D3/D4:配置保存 = 接入点**整表替换**(序 = 优先级序)。
   * `base_url` 单值入参已退役(服务端 400 `endpoints_update_unsupported`)。
   */
  async update(id: string, body: Partial<{
    display_name: string
    /** WO-152 令⑤:业务 ID 更新契约键(服务端只收 `slug`;空串 = 保留现状) */
    slug: string
    driver_name: string
    endpoints: ProviderEndpointInput[]
    protocols: string[]
    config: Record<string, unknown>
    is_active: boolean
    is_public: boolean
  }>): Promise<ProviderInstance> {
    const { data } = await http.patch<ProviderInstanceEnvelope>(`/api/v1/admin/provider-instances/${id}`, body)
    return instanceBody(data.provider_instance)
  },
  async remove(id: string): Promise<{ deleted: boolean; routes_removed: number }> {
    const { data } = await http.delete(`/api/v1/admin/provider-instances/${id}`)
    return data
  },
  /** ACTINIUM_V1 D4:接入点池读面(单源 `channel_endpoints`,顺序 = 优先级序)。 */
  async endpoints(id: string): Promise<ProviderEndpoint[]> {
    const { data } = await http.get<ProviderEndpointsEnvelope>(
      `/api/v1/admin/provider-instances/${id}/endpoints`,
    )
    return data.endpoints.map(endpointBody)
  },
  async probe(id: string): Promise<{ ok: boolean; latency_ms: number; error?: string }> {
    const { data } = await http.post(`/api/v1/admin/provider-instances/${id}/probe`)
    return data
  },
  /** PROTACTINIUM_V1 D4(令⑤):接入点级连通测试(指定行 base_url)。 */
  async probeEndpoint(instanceId: string, endpointId: number): Promise<{ ok: boolean; latency_ms: number; error?: string }> {
    const { data } = await http.post(`/api/v1/admin/provider-instances/${instanceId}/endpoints/${endpointId}/probe`)
    return data
  },
  async catalog(id: string): Promise<{ fetched: number; created: number; updated: number }> {
    const { data } = await http.post(`/api/v1/admin/provider-instances/${id}/catalog`)
    return data
  },
  /** BERKELIUM_V1 D10(令⑩):上游目录预览(不落库)+ 已添加 wire 锚集(置灰用)。 */
  async previewCatalog(id: string): Promise<ProviderCatalogPreviewDto> {
    const { data } = await http.get(`/api/v1/admin/provider-instances/${id}/catalog/preview`)
    return data
  },
  /** BERKELIUM_V1 D10(令⑩):勾选添加(只创建所选且本地不存在者,已存在零改写)。 */
  async bindCatalogModels(id: string, vendorModelIds: string[]): Promise<CatalogBindResultDto> {
    const { data } = await http.post(`/api/v1/admin/provider-instances/${id}/catalog/bind`, { vendor_model_ids: vendorModelIds })
    return data
  },
  /** BERKELIUM_V1 D10(令⑩):清理上游已不存在的模型(apply=false = 差集预检清单)。 */
  async cleanupCatalogModels(id: string, apply: boolean): Promise<CatalogCleanupResultDto> {
    const { data } = await http.post(`/api/v1/admin/provider-instances/${id}/catalog/cleanup`, { apply })
    return data
  },
  /** FERMIUM_V1 D5(令⑥):平台模型同档 —— q 模糊 + 服务端分页(信封回传)。 */
  async instanceModels(
    instanceUid?: string,
    params?: { page?: number, page_size?: number, q?: string },
    signal?: AbortSignal,
  ): Promise<ProviderInstanceModelsEnvelope> {
    const { data } = await http.get<ProviderInstanceModelsEnvelope>(
      `/api/v1/admin/instance-models${qs({
        instance_uid: instanceUid,
        page: params?.page,
        page_size: params?.page_size,
        q: params?.q,
      })}`,
      { signal },
    )
    return { ...data, instance_models: data.instance_models.map(modelBody) }
  },
  async createInstanceModel(instanceId: string, body: {
    vendor_model_id: string
    /** NOBELIUM_V1 D3:上游模型零参数 —— 唯一可写位 = 启停 */
    is_active?: boolean
  }): Promise<ProviderInstanceModel> {
    const { data } = await http.post<ProviderInstanceModelEnvelope>(
      `/api/v1/admin/provider-instances/${instanceId}/models`, body,
    )
    return modelBody(data.instance_model)
  },
  async updateInstanceModel(id: string, body: {
    /** NOBELIUM_V1 D3:上游模型零参数 —— 唯一可写位 = 启停 */
    is_active?: boolean
  }): Promise<ProviderInstanceModel> {
    const { data } = await http.patch<ProviderInstanceModelEnvelope>(`/api/v1/admin/instance-models/${id}`, body)
    return modelBody(data.instance_model)
  },
  /** CALIFORNIUM_V1 D2(CF-05)/NOBELIUM_V1 D3:批量启停/删除(单事务;E340) */
  async batchInstanceModels(body: {
    action: 'set_active' | 'delete'
    ids: string[]
    is_active?: boolean
  }): Promise<InstanceModelBatchResult> {
    const { data } = await http.post<InstanceModelBatchResult>(
      '/api/v1/admin/instance-models/batch', body,
    )
    return data
  },
  /** FERMIUM_V1 D5(令⑥ / Q-7 A):上游模型被引用清单(行菜单「查看引用」)。 */
  async instanceModelReferences(id: string, signal?: AbortSignal): Promise<InstanceModelReferencesEnvelope> {
    const { data } = await http.get<InstanceModelReferencesEnvelope>(
      `/api/v1/admin/instance-models/${id}/references`, { signal },
    )
    return data
  },
  /** CALIFORNIUM_V1 D2(CF-06):管理员代提交凭据(归属 = 操作管理员;E343) */
  async adminCreateInstanceCredential(instanceId: string, body: {
    label?: string
    api_key: string
    auth_method?: string
    account_key?: string
    fields?: Record<string, unknown>
    /** UNHEXHEXIUM_V1 W5:首次提交即可选可见性(默认 public)。 */
    visibility?: 'public' | 'private'
  }): Promise<{ provider_credential: { id: string } }> {
    const { data } = await http.post(
      `/api/v1/admin/provider-instances/${instanceId}/credentials`, body,
    )
    return data
  },
  /** CALIFORNIUM_V1 D2(CF-06):admin 凭据连通性验证(E341) */
  async adminValidateCredential(id: string): Promise<{ valid: boolean, validated_at: number }> {
    const { data } = await http.post(`/api/v1/admin/provider-credentials/${id}/validate`)
    return data
  },
  /** TELLURIUM_V1:人工解除凭证冷却/熔断(不代校验;启用仍走 PATCH is_active)。 */
  async resetAdminCredentialHealth(id: string): Promise<{ reset: boolean }> {
    const { data } = await http.post(`/api/v1/admin/provider-credentials/${id}/health/reset`)
    return data
  },
  async removeInstanceModel(id: string): Promise<void> {
    await http.delete(`/api/v1/admin/instance-models/${id}`)
  },
  /** WO-123 令⑨:管理端凭证分页(筛选 + page/page_size;信封带 total) */
  async allCredentialsPaged(filters: { instance_uid?: string; submitter?: string; page?: number; page_size?: number } = {}): Promise<ProviderCredentialsEnvelope> {
    const { data } = await http.get<ProviderCredentialsEnvelope>(
      `/api/v1/admin/provider-credentials${qs(filters)}`,
    )
    return { provider_credentials: data.provider_credentials.map(credentialBody), total: data.total }
  },
  /** CALIFORNIUM_V1 D2(CF-06):admin 凭据改名/轮换(PATCH label/secret;E301 扩面) */
  async adminUpdateCredential(id: string, body: {
    is_active?: boolean
    label?: string
    secret?: string
    visibility?: 'private' | 'public'
  }): Promise<AdminCredentialUpdateResult> {
    const { data } = await http.patch<AdminCredentialUpdateResult>(`/api/v1/admin/provider-credentials/${id}`, body)
    return data
  },
  async adminSetCredential(id: string, is_active: boolean): Promise<void> {
    await http.patch(`/api/v1/admin/provider-credentials/${id}`, { is_active })
  },
  /** WO-118 令④:管理端凭证批量启停/删除(契约镜像用户端 batch;无属主谓词)。 */
  async adminBatchCredentials(body: { action: 'enable' | 'disable' | 'delete', ids: string[] }): Promise<{ action: string, updated?: number, deleted?: number, requested: number }> {
    const { data } = await http.post('/api/v1/admin/provider-credentials/batch', body)
    return data
  },
  /** UNTRIOCTIUM T12(WO-136 令①⑧):凭据余额/额度(管理面;409 balance_unsupported = 驱动无腿)。 */
  async adminCredentialBalance(channelId: number, channelCredentialId: number): Promise<ChannelBalanceDto> {
    const { data } = await http.get<AdminCredentialBalanceEnvelope>(
      `/api/v1/admin/channels/${channelId}/credentials/${channelCredentialId}/balance`,
    )
    return data.balance
  },
  async adminRevealCredential(id: string): Promise<{ id: string; secret: string; key_hint: string }> {
    const { data } = await http.post<ProviderCredentialSecretEnvelope>(
      `/api/v1/admin/provider-credentials/${id}/reveal`,
    )
    return data.provider_credential
  },
  /** UNQUADNILIUM_V1 令④追补:领取人机验证风控配置(管理面;平台引导凭证走本面)。 */
  async adminClaimCaptchaConfig(id: string): Promise<ClaimCaptchaConfigDto> {
    const { data } = await http.get<ClaimCaptchaConfigDto>(
      `/api/v1/admin/provider-credentials/${id}/claim/captcha-config`,
    )
    return data
  },
  /** UNQUADNILIUM_V1 令④追补:管理面领取(可携前端求解的验证参数)。 */
  async adminCredentialClaim(
    id: string,
    body: { plan_id?: string; captcha_verify_param?: string; captcha_region?: string } = {},
  ): Promise<ClaimQuotaDto> {
    const { data } = await http.post<ClaimQuotaDto>(`/api/v1/admin/provider-credentials/${id}/claim`, body)
    return data
  },
  // ─── 用户面 ──────────────────────────────────────────────────────────────
  // UNBIHEXIUM_V1 D5(业主令⑥):用户面行 = 独立镜像 `ProviderInstanceUserView`
  // (选择器字段子集;与管理面 full DTO 分型,防「合并接口掩盖出口缺列」)。
  async userInstances(): Promise<ProviderInstanceUserView[]> {
    const { data } = await http.get<ProviderInstancesEnvelope & { provider_instances: ProviderInstanceUserView[] }>('/api/v1/provider-instances')
    return data.provider_instances.map(userInstanceBody)
  },
  /** WO-123 令⑨:用户凭证分页(后端 page/page_size;instance_uid = 按实例筛选) */
  async myCredentialsPaged(page: number, pageSize: number, instanceUid?: string, q?: string): Promise<ProviderCredentialsEnvelope> {
    const { data } = await http.get<ProviderCredentialsEnvelope>(
      `/api/v1/provider-credentials${qs({ page, page_size: pageSize, instance_uid: instanceUid, q })}`,
    )
    return { provider_credentials: data.provider_credentials.map(credentialBody), total: data.total }
  },
  async myCredentials(instanceId: string): Promise<ProviderCredential[]> {
    const { data } = await http.get<ProviderCredentialsEnvelope>(
      `/api/v1/provider-instances/${instanceId}/credentials`,
    )
    return data.provider_credentials.map(credentialBody)
  },
  async submitCredential(instanceId: string, body: {
    label?: string
    api_key: string
    account_key?: string
    auth_method?: string
    /** PROTACTINIUM_V1 D1(令①):凭证字段(驱动 credential_schema 声明闭集)。 */
    fields?: Record<string, unknown>
    /** UNHEXHEXIUM_V1 W5:首次提交即可选可见性(默认 public)。 */
    visibility?: 'public' | 'private'
  }, idempotencyKey: string): Promise<ProviderCredential> {
    const { data } = await http.post<ProviderCredentialEnvelope>(
      `/api/v1/provider-instances/${instanceId}/credentials`,
      body,
      idempotencyKey ? { headers: { 'Idempotency-Key': idempotencyKey } } : undefined,
    )
    return credentialBody(data.provider_credential)
  },
  async credential(id: string): Promise<ProviderCredential> {
    const { data } = await http.get<ProviderCredentialEnvelope>(`/api/v1/provider-credentials/${id}`)
    return credentialBody(data.provider_credential)
  },
  /** UNTRIENNIUM_V1 T7(令③/O-102 收口):本人凭证余额/额度(THORIUM D9 端点;
   *  409 balance_unsupported = 驱动无额度腿,调用方安静隐藏)。 */
  async myCredentialBalance(id: string): Promise<ChannelBalanceDto> {
    const { data } = await http.get<ChannelBalanceDto>(`/api/v1/provider-credentials/${id}/balance`)
    return data
  },
  /** UNQUADNILIUM_V1 令②:领取额度(409 claim_unsupported = 驱动无领取腿)。
   *  令④追补:可携前端求解的验证参数(上游 3007 = 领取动作要人机验证)。 */
  async myCredentialClaim(
    id: string,
    body: { plan_id?: string; captcha_verify_param?: string; captcha_region?: string } = {},
  ): Promise<ClaimQuotaDto> {
    const { data } = await http.post<ClaimQuotaDto>(`/api/v1/provider-credentials/${id}/claim`, body)
    return data
  },
  /** UNQUADNILIUM_V1 令④追补:领取人机验证风控配置(前端据此弹/不弹滑块窗口)。 */
  async myCredentialClaimCaptchaConfig(id: string): Promise<ClaimCaptchaConfigDto> {
    const { data } = await http.get<ClaimCaptchaConfigDto>(
      `/api/v1/provider-credentials/${id}/claim/captcha-config`,
    )
    return data
  },
  async updateCredential(id: string, body: { label?: string; is_active?: boolean; visibility?: 'private' | 'public' }): Promise<void> {
    await http.patch(`/api/v1/provider-credentials/${id}`, body)
  },
  async removeCredential(id: string): Promise<void> {
    await http.delete(`/api/v1/provider-credentials/${id}`)
  },
  /** FERMIUM_V1 D6(令⑦):我的凭证批量启停/删除(set-based 单事务 `IN`)。 */
  async batchMyCredentials(body: {
    action: 'enable' | 'disable' | 'delete'
    ids: string[]
  }): Promise<MyCredentialBatchResult> {
    const { data } = await http.post<MyCredentialBatchResult>('/api/v1/provider-credentials/batch', body)
    return data
  },
  async validateCredential(id: string): Promise<CredentialValidateEnvelope> {
    const { data } = await http.post<CredentialValidateEnvelope>(`/api/v1/provider-credentials/${id}/validate`)
    return data
  },
  async revealCredential(id: string): Promise<{ id: string; secret: string; key_hint: string }> {
    const { data } = await http.post<ProviderCredentialSecretEnvelope>(
      `/api/v1/provider-credentials/${id}/reveal`,
    )
    return data.provider_credential
  },
  async credentialMetrics(id: string, since?: number, until?: number): Promise<CredentialMetricsEnvelope> {
    const { data } = await http.get<CredentialMetricsEnvelope>(
      `/api/v1/provider-credentials/${id}/metrics${qs({ since, until })}`,
    )
    return data
  },
  // ─── 上游 OAuth ──────────────────────────────────────────────────────────
  async oauthProviders(instanceId: string, admin = false): Promise<ProviderOAuthProvidersEnvelope> {
    const prefix = admin ? '/api/v1/admin' : '/api/v1'
    const { data } = await http.get<ProviderOAuthProvidersEnvelope>(
      `${prefix}/provider-instances/${instanceId}/oauth-providers`,
    )
    return data
  },
  async oauthStart(instanceId: string, providerId: string, admin = false): Promise<OAuthFlowEnvelope> {
    const prefix = admin ? '/api/v1/admin' : '/api/v1'
    const { data } = await http.post<OAuthFlowEnvelope>(
      `${prefix}/provider-instances/${instanceId}/oauth/start`,
      { provider_id: providerId },
    )
    return data
  },
  async oauthStartQr(instanceId: string, providerId: string, admin = false): Promise<OAuthFlowEnvelope> {
    const prefix = admin ? '/api/v1/admin' : '/api/v1'
    const { data } = await http.post<OAuthFlowEnvelope>(
      `${prefix}/provider-instances/${instanceId}/oauth/start-qr`,
      { provider_id: providerId },
    )
    return data
  },
  async oauthStartSms(instanceId: string, providerId: string, phone: string, admin = false, password?: string): Promise<OAuthFlowEnvelope> {
    const prefix = admin ? '/api/v1/admin' : '/api/v1'
    const { data } = await http.post<OAuthFlowEnvelope>(
      `${prefix}/provider-instances/${instanceId}/oauth/start-sms`,
      password ? { provider_id: providerId, phone, password } : { provider_id: providerId, phone },
    )
    return data
  },
  async oauthComplete(instanceId: string, body: {
    flow_id: string
    code?: string
    poll_credential?: unknown
    label?: string
  }, admin = false): Promise<OAuthFlowEnvelope> {
    const prefix = admin ? '/api/v1/admin' : '/api/v1'
    const { data } = await http.post<OAuthFlowEnvelope>(
      `${prefix}/provider-instances/${instanceId}/oauth/complete`, body,
    )
    return data
  },
  async oauthRefresh(credentialId: string, admin = false): Promise<void> {
    const prefix = admin ? '/api/v1/admin' : '/api/v1'
    await http.post(`${prefix}/provider-credentials/${credentialId}/oauth/refresh`)
  },
}
