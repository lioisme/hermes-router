/**
 * STACK_V1 SD-01:`usersApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { toBool } from '../lib/snapshot'
import { qs } from '../lib/request'
import type { AdminUserAnalyticsDto, AdminUserDetail, AuthEventsPage, AdminUsersPage, UserEnvelope, WalletPageDto, WalletAdjustDto, RevokeSessionsDto, TokenVersionDto } from '../types'

export const usersApi = {

  // ---- users ----
  /** MAGNESIUM_V1 D5:用户域分析(增长/活跃/邮箱/第三方;`days ∈ {7,30,90}`) */
  async analytics(days: 7 | 30 | 90, signal?: AbortSignal): Promise<AdminUserAnalyticsDto> {
    const { data } = await http.get<AdminUserAnalyticsDto>(
      `${endpoints.adminUsersAnalytics}${qs({ days })}`, { signal },
    )
    return data
  },
  /** UNTRISEPTIUM_V1 令③:+ `oauthProvider` 按第三方绑定平台筛选(绑定列表页退役)
   *  业主令⑮:+ `sort`(username|balance,默认 username) / `order`(asc|desc,默认 asc) */
  async users(
    page = 1,
    pageSize = 20,
    q?: string,
    oauthProvider?: string,
    status?: string,
    emailDomain?: string,
    sort?: 'username' | 'balance',
    order?: 'asc' | 'desc',
    signal?: AbortSignal,
  ): Promise<AdminUsersPage> {
    const { data } = await http.get<AdminUsersPage>(
      `${endpoints.adminUsers}${qs({ page, page_size: pageSize, q, oauth_provider: oauthProvider || undefined, status: status || undefined, email_domain: emailDomain || undefined, sort, order })}`, { signal },
    )
    return {
      ...data,
      users: data.users.map(row => ({
        ...row,
        user: { ...row.user, is_active: toBool(row.user?.is_active) },
      })),
    }
  },
  /** 手动创建用户(ATLAS_V1 D7):password 必填;email 可选;201 回传 {user} 快照;
   *  **YTTERBIUM_V1 D2(业主令②):无 `is_admin` 参数** —— 管理员 = 首个注册用户,
   *  建户恒普通用户;`is_tester` 与管理员身份正交(15D D09) */
  async createUser(body: { username: string; password: string; email?: string; email_verified?: boolean; is_tester?: boolean }): Promise<UserEnvelope> {
    const { data } = await http.post<UserEnvelope>(endpoints.adminUsers, body)
    return data
  },
  async resetPassword(userId: number | string, password: string): Promise<void> {
    await http.patch(endpoints.adminUserPassword(userId), { password })
  },
  /** 资料编辑(RECTIFY_V3 D1):username/email 任选更新;UNIQUE 冲突 409;
   * ATLAS_V1 D4:email 双 Option —— 缺省=不动 / null=解绑 / 值=改绑;
   * ATLAS_V1 D3:响应回传 {user} 快照,供行级就地更新 */
  async updateUser(userId: number | string, body: { username?: string; email?: string | null; is_tester?: boolean }): Promise<UserEnvelope> {
    const { data } = await http.patch<UserEnvelope>(endpoints.adminUser(userId), body)
    return data
  },
  /** SUMMIT_V1 D3:出参附新 token_version 快照(行内 vN 徽标就地更新) */
  async revokeSessions(userId: number | string): Promise<TokenVersionDto> {
    const { data } = await http.post<RevokeSessionsDto>(endpoints.adminUserRevokeSessions(userId))
    return data
  },
  /** 用户启停(PORTAL_V2 §5.5);停用即强制登出;操作自己 → 400 cannot_modify_self_status;
   * ATLAS_V1 D3:响应回传 {user} 快照,供行级就地更新 */
  async setUserStatus(userId: number | string, is_active: boolean): Promise<UserEnvelope> {
    const { data } = await http.patch<UserEnvelope>(endpoints.adminUserStatus(userId), { is_active })
    return { user: { ...data.user, is_active: toBool(data.user?.is_active) } }
  },
  /** ORBIT_V1 D5:物理删除用户(级联:密钥/订阅/验证码 CASCADE,call_logs 保留置空归因);
   * 自我 → 400 cannot_delete_self;初始管理员 → 400 cannot_modify_initial_admin */
  async deleteUser(userId: number | string): Promise<void> {
    await http.delete(endpoints.adminUser(userId))
  },
  /** NOVA_V1 D3:单用户详情快照(身份 + 订阅 + 钱包余额;用户信息页管理员视图) */
  async user(userId: string, signal?: AbortSignal): Promise<AdminUserDetail> {
    const { data } = await http.get<AdminUserDetail>(endpoints.adminUser(userId), { signal })
    return data
  },
  /** WO-111 G9-T1(令⑬):按用户名解析详情(出参与 `user()` 逐字节同形;
   *  用户信息页 `/id/{username}` 双轨的管理端数据源;查无此人 404)。 */
  async userByUsername(username: string, signal?: AbortSignal): Promise<AdminUserDetail> {
    const { data } = await http.get<AdminUserDetail>(endpoints.adminUserByUsername(username), { signal })
    return data
  },
  /** NOVA_V1 D3:登录/安全事件时间线(七值事件闭集;分页)。
   *  RHODIUM D9:信封类型与本人面 `meAuthEvents` 同源(`AuthEventsPage`)。 */
  async authEvents(userId: string, page = 1, pageSize = 20, signal?: AbortSignal): Promise<AuthEventsPage> {
    const { data } = await http.get<AuthEventsPage>(
      `${endpoints.adminUserAuthEvents(userId)}${qs({ page, page_size: pageSize })}`, { signal },
    )
    return data
  },

  // ── AURUM_V1 D3:用户钱包(管理端)──
  async userWallet(userId: number | string, page = 1, pageSize = 20, signal?: AbortSignal): Promise<WalletPageDto> {
    const { data } = await http.get<WalletPageDto>(
      `${endpoints.adminUserWallet(userId)}${qs({ page, page_size: pageSize })}`, { signal },
    )
    return data
  },
  /** 充值/扣减(amount 带符号 USD,非零;透支 400 insufficient_balance)。
   *  STACK_V1 SD-05:`idempotencyKey` 必传(同上 —— 资金写不得靠「大概不会重发」) */
  async adjustWallet(userId: number | string, amount: number, memo: string, idempotencyKey: string): Promise<WalletAdjustDto> {
    const { data } = await http.post<WalletAdjustDto>(
      endpoints.adminUserWalletAdjust(userId), { amount, memo },
      { headers: { 'Idempotency-Key': idempotencyKey } },
    )
    return data
  },
}
