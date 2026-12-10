/**
 * STACK_V1 SD-01:`oauthProvidersApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { invalidateServerState, PUBLIC_CONFIG_QUERY_KEY } from '@/lib/query'
import type { OAuthProviderAdminDto, OAuthProvidersAdminEnvelope, OAuthProviderAdminEnvelope, ClientSecretDto } from '../types'

export const oauthProvidersApi = {

  // ── GRANITE_V1 D13:OAuth 提供方治理(密文入库;写后热重建)──
  // APEX_V1 D7:声明面扩列(kind/display_name/icon_key/config_fields/config)+
  // 自建平台新建/删除面(POST/DELETE;builtin 删除 400 只读)
  async oauthProviders(signal?: AbortSignal): Promise<OAuthProviderAdminDto[]> {
    const { data } = await http.get<OAuthProvidersAdminEnvelope>(endpoints.adminOauthProviders, { signal })
    return data.providers
  },
  /** ZENITH_V1 D16:凭据更新 —— is_enabled 缺省 = 保留后端原行值(D16 三态);
   *  client_id 缺省 = 保留;client_secret 缺省 = 保留原密文;
   *  APEX D7:display_name/config 同构三态(缺省 = 保留) */
  async updateOauthProvider(provider: string, body: {
    client_id?: string
    client_secret?: string
    is_enabled?: boolean
    display_name?: string
    /** BERKELIUM_V1 D4(令③)三态:缺省 = 保留;空串 = 清除;非空 = 更新 */
    icon_url?: string
    config?: Record<string, unknown>
  }): Promise<OAuthProviderAdminDto> {
    const { data } = await http.patch<OAuthProviderAdminEnvelope>(endpoints.adminOauthProvider(provider), body)
    // ST-04:平台启停/凭据配置改变 `/api/v1/public/config.oauth.providers`(登录页按钮集)
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
    return data.provider
  },
  /** APEX_V1 D7:新建自建平台(端点/映射全量由表单声明;201 快照) */
  async createOauthProvider(body: {
    provider: string
    display_name: string
    /** BERKELIUM_V1 D4(令③):图标 URL(可选;http/https) */
    icon_url?: string
    config: Record<string, unknown>
    client_id: string
    client_secret: string
    is_enabled?: boolean
  }): Promise<OAuthProviderAdminDto> {
    const { data } = await http.post<OAuthProviderAdminEnvelope>(endpoints.adminOauthProviders, body)
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
    return data.provider
  },
  /** APEX_V1 D7:删除自建平台(builtin → 400 oauth_provider_builtin_readonly) */
  async deleteOauthProvider(provider: string): Promise<void> {
    await http.delete(endpoints.adminOauthProvider(provider))
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
  },
  /** ZENITH_V1 D6:client_secret 明文回看(编辑态显示原文;未配置 404) */
  async revealOauthProviderSecret(provider: string, signal?: AbortSignal): Promise<ClientSecretDto> {
    const { data } = await http.get<ClientSecretDto>(endpoints.adminOauthProviderReveal(provider), { signal })
    return data
  },
}
// UNTRISEPTIUM_V1 令③:oauthProviderBindings 分页面退役
// (按绑定筛选收敛到用户列表 `GET /admin/users?oauth_provider=…`)
