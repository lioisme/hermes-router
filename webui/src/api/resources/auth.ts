/**
 * STACK_V1 SD-01:`authApi` —— 注册/登录/刷新/验证码/自助资料/OAuth 身份(匿名与本人面)
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http, storeTokens, loadRefreshToken } from '../http'
import { endpoints } from '../endpoints'
import { qs } from '../lib/request'
import type { TokenPair, MeResponse, AuthEventsPage, OAuthIdentityDto, OAuthDirectory, PublicConfig, OAuthAuthorizeDto, OAuthIdentitiesEnvelope, OAuthDirectoryDto, RegisterReceiptDto, RegisterOutcomeDto, RepoStatsDto, SessionListDto, SessionBatchResult } from '../types'

export const authApi = {
  async publicConfig(signal?: AbortSignal): Promise<PublicConfig> {
    const { data } = await http.get<PublicConfig>(endpoints.publicConfig, { signal })
    return data
  },
  /** UNPENTENNIUM D2:关于页 stars 徽标数据源(服务端代理 GitHub,60s 缓存;
   *  fail-open:上游不可达/限流 = null → 徽标呈「—」) */
  async publicRepoStats(signal?: AbortSignal): Promise<RepoStatsDto> {
    const { data } = await http.get<RepoStatsDto>(endpoints.publicRepoStats, { signal })
    return data
  },
  /** 注册仅创建用户（后端不签发令牌），成功后用同一凭据登录完成自动登录。
   * PORTAL_V3:开邮箱验证时 register 后 login 会被 403 email_not_verified 拦截 ——
   * 此时跳过登录并返回 verificationRequired=true,由前端验证码步完成后登录。
   * ATLAS_V1 D4:email 可选(email_enabled=false 时省略;后端忽略该字段存 NULL)。 */
  async register(body: { username: string; email?: string; password: string; invite?: string }): Promise<RegisterOutcomeDto> {
    const { data } = await http.post<RegisterReceiptDto>(
      endpoints.register, body, { anonymous: true },
    )
    const verificationRequired = data.email_verification_required === true
    const me = verificationRequired ? null : await this.login(body.username, body.password, true)
    return { me, verificationRequired }
  },
  async login(username: string, password: string, remember: boolean): Promise<MeResponse> {
    const { data } = await http.post<TokenPair>(endpoints.login, { username, password }, { anonymous: true })
    storeTokens(data.access_token, data.refresh_token, remember)
    return this.me()
  },
  /** 业主令②:邮箱验证码登录(恒 202;仅已验证邮箱实发)。 */
  async emailOtpRequest(email: string): Promise<void> {
    await http.post(endpoints.emailOtpRequest, { email }, { anonymous: true })
  },
  async emailOtpVerify(email: string, code: string, remember: boolean): Promise<MeResponse> {
    const { data } = await http.post<TokenPair>(
      endpoints.emailOtpVerify,
      { email, code },
      { anonymous: true },
    )
    storeTokens(data.access_token, data.refresh_token, remember)
    return this.me()
  },
  /** Revoke the current session on the server, then clear local tokens. */
  async logout(): Promise<void> {
    try {
      await http.post(endpoints.logout)
    }
    catch {
      // Local logout must still succeed when the session is already gone.
    }
  },
  async sessions(signal?: AbortSignal): Promise<SessionListDto> {
    const { data } = await http.get<SessionListDto>(endpoints.sessions, { signal })
    return data
  },
  async revokeSessions(ids: string[], op: 'revoke' | 'delete'): Promise<SessionBatchResult> {
    const { data } = await http.post<SessionBatchResult>(endpoints.sessionsBatch, { ids, op })
    return data
  },
  async me(): Promise<MeResponse> {
    const { data } = await http.get<MeResponse>(endpoints.me)
    return data
  },
  /** RHODIUM_V1 D9(要求⑨):本人登录与安全事件 —— 与
   *  `GET /admin/users/{id}/auth-events` 同投影同形状,主体恒取会话身份,
   *  路径不接受他人 id ⇒ 资料页指标集不因身份而少一项。 */
  async meAuthEvents(page = 1, pageSize = 20, signal?: AbortSignal): Promise<AuthEventsPage> {
    const { data } = await http.get<AuthEventsPage>(
      `${endpoints.meAuthEvents}${qs({ page, page_size: pageSize })}`, { signal },
    )
    return data
  },
  async refresh(): Promise<TokenPair | null> {
    const refresh = loadRefreshToken()
    if (!refresh) return null
    try {
      const { data } = await http.post<TokenPair>(endpoints.refresh, { refresh_token: refresh }, { anonymous: true })
      return data
    }
    catch {
      return null
    }
  },

  // ── PORTAL_V3 D4:验证码三流程(202/防枚举;发信异步) ──
  /** 验证邮箱(免登录;注册后自动登录态/未登录态皆可) */
  async verifyEmail(usernameOrEmail: string, code: string): Promise<void> {
    await http.post(endpoints.emailVerify, { username_or_email: usernameOrEmail, code })
  },
  /** 重发注册验证码(429 email_resend_limited 由调用方 toast) */
  async resendVerification(usernameOrEmail: string): Promise<void> {
    await http.post(endpoints.resendVerification, { username: usernameOrEmail })
  },
  /** 换绑第一步:验旧密码 → 码发新邮箱(202;409 email_taken 即时反馈) */
  async changeEmail(newEmail: string, currentPassword: string): Promise<void> {
    await http.post(endpoints.emailChange, { new_email: newEmail, current_password: currentPassword })
  },
  /** 换绑第二步:码 + 新邮箱(target 绑定) */
  async changeEmailConfirm(newEmail: string, code: string): Promise<void> {
    await http.post(endpoints.emailChangeConfirm, { new_email: newEmail, code })
  },
  /** 忘记密码第一步(202 一律,防枚举) */
  async requestPasswordReset(usernameOrEmail: string): Promise<void> {
    await http.post(endpoints.passwordReset, { username_or_email: usernameOrEmail })
  },
  /** 忘记密码第二步:码 + 新密码(成功后全端登出) */
  async confirmPasswordReset(usernameOrEmail: string, code: string, newPassword: string): Promise<void> {
    await http.post(endpoints.passwordResetConfirm, {
      username_or_email: usernameOrEmail, code, new_password: newPassword,
    })
  },

  // ── PORTAL_V3 D5:自助资料(全部密码确认) ──
  /** 自助改名(409 username_reserved/username_taken 由错误码本地化) */
  async changeUsername(username: string, currentPassword: string): Promise<void> {
    await http.patch(endpoints.username, { username, current_password: currentPassword })
  },
  /** 自助改密(成功后 token_version 已 bump,调用方须本地登出) */
  async changePassword(currentPassword: string, newPassword: string): Promise<void> {
    await http.patch(endpoints.password, { current_password: currentPassword, new_password: newPassword })
  },

  // ── AURUM_V1 D8:OAuth 授权码登录(state cookie 由服务端 Set-Cookie 闭环) ──
  /** 发起登录流:返回 GitHub 授权页 URL(前端 location.href 跳转) */
  async oauthStart(provider: string): Promise<OAuthAuthorizeDto> {
    const { data } = await http.post<OAuthAuthorizeDto>(endpoints.oauthStart(provider))
    return data
  },
  /** 发起绑定流(已登录;需当前密码;无密码账号免验) */
  async oauthLinkStart(provider: string, currentPassword?: string): Promise<OAuthAuthorizeDto> {
    const { data } = await http.post<OAuthAuthorizeDto>(endpoints.oauthLinkStart(provider), {
      current_password: currentPassword ?? '',
    })
    return data
  },
  /** 回调交换:登录/建号 → TokenPair;绑定模式 → {linked:true}(SPA /auth 页调用) */
  async oauthCallback(provider: string, code: string, state: string): Promise<TokenPair | { linked: true; provider: string }> {
    const { data } = await http.post<TokenPair | { linked: true; provider: string }>(
      endpoints.oauthCallback(provider), { code, state },
    )
    return data
  },
  async oauthIdentities(signal?: AbortSignal): Promise<OAuthIdentityDto[]> {
    const { data } = await http.get<OAuthIdentitiesEnvelope>(endpoints.oauthIdentities, { signal })
    return data.identities
  },
  /** VANTAGE_V1 D6(VO-11):互联页目录(声明面 × 本人链接集;单请求零 join) */
  async oauthDirectory(signal?: AbortSignal): Promise<OAuthDirectory> {
    const { data } = await http.get<OAuthDirectoryDto>(endpoints.oauthDirectory, { signal })
    // 字段缺失 = 未升级后端(旧形态解绑恒可用)⇒ 缺省 true,不做代码兜底名那类臆造
    return { providers: data.providers, unbindEnabled: data.unbind_enabled ?? true }
  },
  /** FORGE_V1 D9:档案手动刷新(60s per-user 节流在后端) */
  async oauthProfileRefresh(provider: string): Promise<OAuthIdentityDto> {
    const { data } = await http.post<OAuthIdentityDto>(endpoints.oauthProfileRefresh(provider))
    return data
  },
  async oauthUnbind(provider: string): Promise<void> {
    await http.delete(endpoints.oauthIdentity(provider))
  },
}
