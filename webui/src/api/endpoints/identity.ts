/**
 * 通用平台域端点常量(APEX_V1 D6,要求⑥围栏的呈现层刀口)。
 *
 * 归属台账(历史任务书 D6·R1 / ARCHITECTURE 围栏章):身份认证(auth 族)、
 * 用户管理与安全事件、邮件(发送池/模板/主题)、保留名、OAuth 提供方治理、
 * 邀请关系、备份恢复。
 * TANTALUM_V1 D8(TA-07b):价值账户(钱包/兑换码)、订阅指派桥接整体迁往
 * `endpoints/economy.ts`(经济域)—— 本文件回归纯通用域,AX3 断言:禁出现
 * 业务域路径字面量(提供商·渠道 / 上下游模型 / 计划 / 用量 / 密钥 / 目录词 /
 * 钱包 / 兑换,词表见审计脚本)。
 */
export const identityEndpoints = {
  // CRAFT_V1 D11: 公开配置(无鉴权;登录页品牌/开关预读)
  publicConfig: '/api/v1/public/config',
  // UNPENTENNIUM D2:关于页 stars 徽标数据源(服务端代理 GitHub repo API)
  publicRepoStats: '/api/v1/public/repo/stats',
  // auth
  register: '/api/v1/auth/register',
  login: '/api/v1/auth/login',
  emailOtpRequest: '/api/v1/auth/email-otp/request',
  emailOtpVerify: '/api/v1/auth/email-otp/verify',
  refresh: '/api/v1/auth/refresh',
  me: '/api/v1/auth/me',
  logout: '/api/v1/auth/logout',
  sessions: '/api/v1/auth/sessions',
  sessionsBatch: '/api/v1/auth/sessions/batch',
  // RHODIUM_V1 D9(业主要求⑨):本人安全事件时间线(与 admin 面同投影同形状)
  meAuthEvents: '/api/v1/auth/me/auth-events',
  // PORTAL_V3 D4/D5:验证码三流程 + 自助资料(链接式 /auth/verify 已退役)
  emailVerify: '/api/v1/auth/email/verify',
  resendVerification: '/api/v1/auth/resend-verification',
  emailChange: '/api/v1/auth/email/change',
  emailChangeConfirm: '/api/v1/auth/email/change/confirm',
  passwordReset: '/api/v1/auth/password/reset',
  passwordResetConfirm: '/api/v1/auth/password/reset/confirm',
  username: '/api/v1/auth/username',
  password: '/api/v1/auth/password',
  // AURUM_V1 D8:OAuth 授权码登录(呈现层 iam;APEX_V1 D7 平台无关)
  oauthStart: (provider: string) => `/api/v1/auth/oauth/${provider}/start`,
  oauthLinkStart: (provider: string) => `/api/v1/auth/oauth/${provider}/link/start`,
  oauthCallback: (provider: string) => `/api/v1/auth/oauth/${provider}/callback`,
  oauthIdentities: '/api/v1/auth/oauth/identities',
  // VANTAGE_V1 D6(VO-11):声明面 × 本人链接集(互联页唯一数据源)
  oauthDirectory: '/api/v1/auth/oauth/directory',
  // FORGE_V1 D9:档案手动刷新(服务端出站公开端点;仅本人)
  oauthProfileRefresh: (provider: string) => `/api/v1/auth/oauth/identities/${provider}/refresh`,
  oauthIdentity: (provider: string) => `/api/v1/auth/oauth/${provider}`,

  // admin · 用户域
  adminUsers: '/api/v1/admin/users',
  adminUsersAnalytics: '/api/v1/admin/users/analytics',
  adminUsersBatch: '/api/v1/admin/users/batch',
  adminUser: (id: number | string) => `/api/v1/admin/users/${id}`,
  // WO-111 G9-T1(令⑬):username→user 只读解析(`/id/{username}` 双轨管理端数据源)
  adminUserByUsername: (username: string) =>
    `/api/v1/admin/users/by-username/${encodeURIComponent(username)}`,
  adminUserStatus: (id: number | string) => `/api/v1/admin/users/${id}/status`,
  adminUserPassword: (id: number | string) => `/api/v1/admin/users/${id}/password`,
  adminUserRevokeSessions: (id: number | string) => `/api/v1/admin/users/${id}/revoke-sessions`,
  // GRANITE_V1 D11:用户安全事件审计
  adminUserAuthEvents: (id: string) => `/api/v1/admin/users/${encodeURIComponent(id)}/auth-events`,

  // RUTHENIUM_V1 D11:邀请域
  // VANADIUM_V1 D4(V114):码面退役 —— 管理端只剩只读关系台账
  adminInviteRelations: '/api/v1/admin/invite-relations',
  myInvites: '/api/v1/invites',

  // CRAFT_V1 D15: 备份/恢复(字节流)
  adminBackup: '/api/v1/admin/backup',
  adminRestore: '/api/v1/admin/restore',
  // PINNACLE_V1 D0:主密钥轮换(四密文域重密封;仅初始管理员)
  adminRotateSecret: '/api/v1/admin/rotate-secret',
  // T13:归档状态/清单 + 立即归档(管理面数据管理)
  adminArchive: '/api/v1/admin/archive',
  adminArchiveRun: '/api/v1/admin/archive/run',
  // T7:归档文件管理(分页清单 / 单文件下载 / 批量删除)
  adminArchiveRuns: '/api/v1/admin/archive/runs',
  adminArchiveRunDownload: (id: number) => `/api/v1/admin/archive/runs/${id}/download`,
  adminArchiveBatch: '/api/v1/admin/archive/runs/batch',

  // PORTAL_V3 D9:发件邮箱池
  adminMailSenders: '/api/v1/admin/mail-senders',
  adminMailSendersBatch: '/api/v1/admin/mail-senders/batch',
  adminMailSender: (id: number) => `/api/v1/admin/mail-senders/${id}`,
  adminMailSenderTest: (id: number) => `/api/v1/admin/mail-senders/${id}/test`,
  adminMailSenderReveal: (id: number) => `/api/v1/admin/mail-senders/${id}/reveal`,
  // TERRA_V1 D3/VM-04:投递记录与死信(只读 + 手动清理)
  adminMailOutbox: '/api/v1/admin/mail-outbox',
  adminMailOutboxPurge: '/api/v1/admin/mail-outbox/purge',
  // UNTRISEPTIUM_V1 令④:邮箱域名分布(识别管理/邮件中心同源)
  adminMailEmailDomainStats: '/api/v1/admin/mail/email-domain-stats',
  // UNQUADUNIUM_V1 令④:邮箱识别规则(与客户端/厂商识别同构;清单 = 数据)
  adminEmailDomainRules: '/api/v1/admin/email-domain-rules',
  adminEmailDomainRuleItem: (id: number) => `/api/v1/admin/email-domain-rules/${id}`,
  adminEmailDomainRulesBatchOp: '/api/v1/admin/email-domain-rules/batch-op',
  adminEmailDomainRulesRestore: '/api/v1/admin/email-domain-rules/restore',
  // AURUM_V1 D6/D7:保留名群组(旧 /admin/reserved-usernames 端点族已退役)
  adminReservedGroups: '/api/v1/admin/reserved-groups',
  adminReservedGroup: (id: number) => `/api/v1/admin/reserved-groups/${id}`,
  adminReservedGroupSeed: (id: number) => `/api/v1/admin/reserved-groups/${id}/seed`,
  adminReservedGroupsRestore: '/api/v1/admin/reserved-groups/restore',
  adminReservedNames: '/api/v1/admin/reserved-names',
  adminReservedName: (name: string) => `/api/v1/admin/reserved-names/${encodeURIComponent(name)}`,
  // OPAL_V1 D11:客户端身份白名单(排行榜客户端维字典;写后热重建)
  adminClientWhitelist: '/api/v1/admin/client-whitelist',
  adminClientWhitelistItem: (id: number) => `/api/v1/admin/client-whitelist/${id}`,
  adminClientWhitelistRestore: '/api/v1/admin/client-whitelist/restore',
  // STRONTIUM_V1 D10:批量启停/删除(令⑱)
  adminClientWhitelistBatchOp: '/api/v1/admin/client-whitelist/batch-op',
  // ORBIT_V1 D3:邮件模板集 + GRANITE D6/D7 主题绑定(activate 族已退役;
  // APOGEE D6.3-G11:对应死常量物理清除,AP13 禁回潮)
  adminMailTemplateSets: '/api/v1/admin/mail-template-sets',
  adminMailTemplateSet: (id: number) => `/api/v1/admin/mail-template-sets/${id}`,
  adminMailTemplateSetSlot: (id: number) => `/api/v1/admin/mail-template-sets/${id}/templates`,
  adminMailTemplateSetPreview: (id: number) => `/api/v1/admin/mail-template-sets/${id}/preview`,
  adminMailTemplateSetTest: (id: number) => `/api/v1/admin/mail-template-sets/${id}/test`,
  adminMailThemes: '/api/v1/admin/mail-themes',
  // PRISM_V1 D7:内置主题查看与一键实例化 + 绑定一键恢复
  adminMailThemeContent: (theme: string) => `/api/v1/admin/mail-themes/${encodeURIComponent(theme)}/content`,
  adminMailThemeInstantiate: (theme: string) => `/api/v1/admin/mail-themes/${encodeURIComponent(theme)}/instantiate`,
  adminMailTemplateBindingsRestore: '/api/v1/admin/mail-template-bindings/restore',
  adminMailTemplateBindings: '/api/v1/admin/mail-template-bindings',
  // GRANITE_V1 D13 / APEX_V1 D7:OAuth 提供方治理(内置 ∪ 自建)
  adminOauthProviders: '/api/v1/admin/oauth-providers',
  adminOauthProvider: (provider: string) => `/api/v1/admin/oauth-providers/${encodeURIComponent(provider)}`,
  adminOauthProviderReveal: (provider: string) => `/api/v1/admin/oauth-providers/${encodeURIComponent(provider)}/reveal`,
  // CHROMA_V1 D4(业主要求④):对外线路登记(逐线启停;旧 settings 单键退役)
  adminIngressLines: '/api/v1/admin/ingress-lines',
  adminIngressLinesBatch: '/api/v1/admin/ingress-lines/batch',
  adminIngressLine: (id: number) => `/api/v1/admin/ingress-lines/${id}`,
  adminIngressLinesOrder: '/api/v1/admin/ingress-lines/order',
} as const
