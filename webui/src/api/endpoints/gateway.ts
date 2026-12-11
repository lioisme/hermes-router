/**
 * token 网关业务域端点常量(APEX_V1 D6,要求⑥围栏的业务侧)。
 *
 * 归属台账(历史任务书 D6·R1):厂商/渠道/接入点/凭据、上游/平台模型、
 * 分流路由、用量统计(call_logs)、API 密钥、模型目录访问。
 * TANTALUM_V1 D8:计划与订阅、额度窗口整体迁往 `endpoints/economy.ts`
 * (经济域;计划治理 adminPlans 族随迁)。
 * 与通用域的唯一前端耦合 = `http.ts` 共享内核(token 刷新/错误归一)。
 */
export const gatewayEndpoints = {
  // gateway(用户)
  gatewayModels: '/v1/models',
  // GERMANIUM_V1 D5:目录富化走自有面(方言四字段信封禁扩键;ADR-GE5)
  // BERKELIUM_V1 D7(令⑥):日桶 Uptime 随本端点行内嵌,独立 uptime 端点退役。
  gatewayCatalogModels: '/api/v1/catalog/models',
  gatewayUsageLogs: '/api/v1/usage/logs',
  gatewayUsageSummary: '/api/v1/usage/summary',
  gatewayUsageTimeseries: '/api/v1/usage/timeseries',
  gatewayUsageDaily: '/api/v1/usage/daily',
  // TECHNETIUM_V1(第三十七次业主后令):公开排行榜(三维一次并出;口径服务端直出)
  analyticsRankings: '/api/v1/analytics/rankings',
  chatCompletions: '/v1/chat/completions',
  // API keys(G-AP1:管理仅 JWT;网关调用接受 Bearer {prefix}-… 密钥;RECTIFY_V1 D5)
  keys: '/api/v1/keys',
  keysBatch: '/api/v1/keys/batch',
  key: (id: number) => `/api/v1/keys/${id}`,
  // OSMIUM_V1 D2(V65):完整明文的唯一出口 = 单实体按需回看(列表只出掩码)
  keyReveal: (id: number) => `/api/v1/keys/${id}/reveal`,

  // admin · 上游域(FERRUM_V1 D3:厂商面退役 —— `/api/v1/admin/vendors` 与两域上游 OAuth
  // 端点常量随服务端路由删除;接入/凭据池等仍在的子表端点保留)
  adminChannelsBatch: '/api/v1/admin/channels/batch',
  // YTTRIUM_V1 D1.6 + PRASEODYMIUM_V1 D8:腿熔断快照(全局;前端按渠道过滤呈现)
  adminChannelsHealth: '/api/v1/admin/channels/health',
  // SAMARIUM_V1 D7:余额查询(驱动 query_balance 端口;能力按声明分叉)
  adminChannelCredentialBalance: (id: number, credentialId: number) => `/api/v1/admin/channels/${id}/credentials/${credentialId}/balance`,
  adminPhysicalModelsBatch: '/api/v1/admin/physical-models/batch',
  adminVirtualModels: '/api/v1/admin/virtual-models',
  adminVirtualModelsBatch: '/api/v1/admin/virtual-models/batch',
  adminVirtualModelRoutes: (id: number) => `/api/v1/admin/virtual-models/${id}/routes`,
  adminVirtualModelRoutesBatch: (id: number) => `/api/v1/admin/virtual-models/${id}/routes/batch`,
  adminVirtualModelRoute: (id: number, routeId: number) => `/api/v1/admin/virtual-models/${id}/routes/${routeId}`,
  adminVirtualModelRouteHealthReset: (id: number, routeId: number) =>
    `/api/v1/admin/virtual-models/${id}/routes/${routeId}/health/reset`,
  // 公共模型标签库(平台模型多选引用;候选集唯一来源)
  adminModelTags: '/api/v1/admin/model-tags',
  adminModelTag: (id: number) => `/api/v1/admin/model-tags/${id}`,
  publicCatalogTags: '/api/v1/catalog/tags',
  // UNBIOCTIUM_V1 批5 U5-1(业主令⑦):模型数据同步器统一入口
  // (价格同步为其一部分;旧 /admin/price-sync/* 与 /admin/catalog/sync/models_dev 退役)
  adminModelSyncStatus: '/api/v1/admin/model-sync/status',
  adminModelSyncRun: (task: string) => `/api/v1/admin/model-sync/${encodeURIComponent(task)}/run`,
  // WO-164 令④:目录元数据 → 平台模型(唯一匹配 + 锁 + 错配报告)
  adminModelSyncMetadata: '/api/v1/admin/model-sync/metadata/run',
  // WO-164 令⑦:法务页(公开只读 + 管理读写)
  publicLegal: (kind: string) => `/api/v1/public/legal/${encodeURIComponent(kind)}`,
  adminLegal: '/api/v1/admin/legal',
  // YTTERBIUM_V1 D3(业主令③):模型厂商识别规则注册表(对标 client-whitelist,
  // 但归口**业务/网关域** —— 识别规则与目录/归因同域,非身份域)
  adminModelVendorRules: '/api/v1/admin/model-vendor-rules',
  adminModelVendorRuleItem: (id: number) => `/api/v1/admin/model-vendor-rules/${id}`,
  // BROMINE_V1 D7（令⑧）：批量启停/删除（与 client-whitelist 同律）
  adminModelVendorRulesBatchOp: '/api/v1/admin/model-vendor-rules/batch-op',
  // WO-166 令⑥:一键恢复内置种子(与客户端识别同律)
  adminModelVendorRulesRestore: '/api/v1/admin/model-vendor-rules/restore',
  // 再归因沿用 ops 面单一重算入口(不另立「只重算厂商维」重复端)
  // PRASEODYMIUM_V1:路由策略体系(ADR-P1/P3/P4/P6)
  adminRoutingPolicies: '/api/v1/admin/routing-policies',
  adminRoutingPolicy: (id: number) => `/api/v1/admin/routing-policies/${id}`,
  adminVmRoutingPolicy: (id: number) => `/api/v1/admin/virtual-models/${id}/routing-policy`,
  adminChannelAccountWindowReset: (id: number) => `/api/v1/admin/channels/${id}/account-window/reset`,
  // HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):账号禁用窗列表(DB 生效行 + 本实例 TTL 窗)
  adminAccountBlocks: '/api/v1/admin/account-blocks',
  // HYDRARGYUM_V1 D6(第七十次业主令③):错误契约登记簿(码字典 + 治理面)
  adminErrorRegistry: '/api/v1/admin/error-registry',
  adminErrorRegistryCode: (code: string) => `/api/v1/admin/error-registry/${encodeURIComponent(code)}`,
  adminErrorRules: '/api/v1/admin/error-rules',
  adminErrorRulesReorder: '/api/v1/admin/error-rules/reorder',
  adminErrorRule: (id: number) => `/api/v1/admin/error-rules/${id}`,
  adminRoutingDecisionReplay: (requestId: string) => `/api/v1/admin/routing-decisions/${encodeURIComponent(requestId)}`,
  // admin · 用量域(APEX_V1 D4:时序新形态 = 提供商 ⑧ 用量趋势数据源)
  adminUsageLogs: '/api/v1/admin/usage/logs',
  // 管理面调用撮合轨迹。
  adminUsageMatches: (requestId: string) =>
    `/api/v1/admin/usage/logs/${encodeURIComponent(requestId)}/matches`,
  // GALLIUM_V1 D6:失败分诊(六值恒六行 + unattributed + protection_rejected)
  adminUsageSources: '/api/v1/admin/usage/sources',
  adminUsageSummary: '/api/v1/admin/usage/summary',
  // PLATINUM_V2 D6:速度 / 首字中位数(精确 + 估算两档)
  adminUsageSpeed: '/api/v1/admin/usage/speed',
  // PLATINUM_V2 D2/D4:模型目录事实 / 源(UNBIOCTIUM 批4 令⑥:别名端点全链删除)
  adminCatalogModels: '/api/v1/admin/catalog/models',
  adminCatalogSources: '/api/v1/admin/catalog/sources',
  adminCatalogSource: (kind: string) => `/api/v1/admin/catalog/sources/${encodeURIComponent(kind)}`,
  adminUsageDaily: '/api/v1/admin/usage/daily',
  adminUsageTimeseries: '/api/v1/admin/usage/timeseries',
  // WO-164 令③:调试模式(设置/状态/报文列表/详情/清理)
  adminDebugStatus: '/api/v1/admin/debug/status',
  adminDebugSettings: '/api/v1/admin/debug/settings',
  adminDebugCaptures: '/api/v1/admin/debug/captures',
  adminDebugCapture: (requestId: string) =>
    `/api/v1/admin/debug/captures/${encodeURIComponent(requestId)}`,
  adminDebugCleanup: '/api/v1/admin/debug/captures/cleanup',
  // FERRUM_V1 D11(FR-29 类):PLUTONIUM 期双边市场/生产者市场 13 枚端点常量
  // 随 `marketplace` 域退役整体删除(路由 404、src 零消费者)。
} as const
