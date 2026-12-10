/**
 * OAuth 域 API 面(FORGE_V1 D8):用户侧五端点与呈现层管理面方法的唯一
 * 出口 —— 宿主页面(Login/Settings/Profile)仅经本模块引用,不直接触达
 * `api/authApi`/`api/adminApi` 的 oauth 方法域。
 */
import { apiErrorMessage, authApi, oauthProvidersApi } from '@/api'
import type { OAuthDirectory, OAuthDirectoryEntry, OAuthIdentityDto } from '@/api'

export const oauthApi = {
  /** POST /auth/oauth/{provider}/start(匿名;返回授权页 URL) */
  start: (provider: string) => authApi.oauthStart(provider),
  /** POST /auth/oauth/{provider}/link/start(仅本人;当前密码确认由调用方收集) */
  linkStart: (provider: string, currentPassword?: string) =>
    authApi.oauthLinkStart(provider, currentPassword),
  /** POST /auth/oauth/{provider}/callback(state 双重提交由后端 cookie 闭环) */
  callback: (provider: string, code: string, state: string) =>
    authApi.oauthCallback(provider, code, state),
  /** GET /auth/oauth/identities(当前用户已绑身份,含 FORGE_V1 D9 档案字段) */
  identities: (signal?: AbortSignal) => authApi.oauthIdentities(signal),
  /** VANTAGE_V1 D6(VO-11):GET /auth/oauth/directory(可用平台 ∪ 本人绑定) */
  directory: (signal?: AbortSignal) => authApi.oauthDirectory(signal),
  /** FORGE_V1 D9:档案手动刷新(服务端出站公开端点;60s 节流在后端) */
  refreshProfile: (provider: string) => authApi.oauthProfileRefresh(provider),
  /** DELETE /auth/oauth/{provider}(解绑;剩余登录通道守卫在后端) */
  unbind: (provider: string) => authApi.oauthUnbind(provider),
}

export const oauthAdminApi = {
  list: oauthProvidersApi.oauthProviders,
  create: oauthProvidersApi.createOauthProvider,
  update: oauthProvidersApi.updateOauthProvider,
  remove: oauthProvidersApi.deleteOauthProvider,
  reveal: oauthProvidersApi.revealOauthProviderSecret,
}
// UNTRISEPTIUM_V1 令③:bindings 分页面退役(筛选收敛到用户列表 oauth_provider 参数)

export { apiErrorMessage }

export type { OAuthDirectory, OAuthDirectoryEntry, OAuthIdentityDto }
