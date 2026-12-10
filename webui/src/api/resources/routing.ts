/**
 * PRASEODYMIUM_V1:`routingApi` —— 路由策略体系资源域(ADR-P1/P3/P4/P6)。
 * 策略注册表 CRUD / 平台模型与渠道挂靠 / 归因规则 CRUD+重排 / 账号窗解除 /
 * 决策链回放。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type {
  AccountBlocksEnvelope,
  ErrorRegistryEnvelope,
  AccountWindowResetEnvelope,
  LegHealthEnvelope,
  ErrorRuleDto,
  ErrorRuleEnvelope,
  ErrorRulesEnvelope,
  ErrorRulesReorderEnvelope,
  LegHealthRowDto,
  PolicyBindingEnvelope,
  RoutingDecisionDto,
  RoutingDecisionsEnvelope,
  RoutingPoliciesEnvelope,
  RoutingPolicyDto,
  RoutingPolicyEnvelope,
} from '../types'

export const routingApi = {
  // ── 策略注册表(路由层 ∪ 凭证调度层共一注册表)──
  async policies(signal?: AbortSignal): Promise<RoutingPolicyDto[]> {
    const { data } = await http.get<RoutingPoliciesEnvelope>(
      endpoints.adminRoutingPolicies,
      { signal },
    )
    return data.items
  },
  async createPolicy(body: {
    name: string
    kind: string
    params?: Record<string, unknown>
    is_active?: boolean
  }): Promise<RoutingPolicyDto> {
    const { data } = await http.post<RoutingPolicyEnvelope>(
      endpoints.adminRoutingPolicies,
      body,
    )
    return data.routing_policy
  },
  async updatePolicy(
    id: number,
    body: { name: string; kind: string; params?: Record<string, unknown>; is_active?: boolean },
  ): Promise<RoutingPolicyDto> {
    const { data } = await http.patch<RoutingPolicyEnvelope>(
      endpoints.adminRoutingPolicy(id),
      body,
    )
    return data.routing_policy
  },
  async deletePolicy(id: number): Promise<void> {
    await http.delete(endpoints.adminRoutingPolicy(id))
  },
  /** 平台模型挂靠/解绑(null = 跟随旧列,绞杀者回滚位) */
  async setVmPolicy(id: number, routingPolicyId: number | null): Promise<number | null> {
    const { data } = await http.patch<PolicyBindingEnvelope>(endpoints.adminVmRoutingPolicy(id), {
      routing_policy_id: routingPolicyId,
    })
    return data.routing_policy_id
  },
  /** 账号窗人工解除(AC-RG4;幂等)。HYDRARGYUM_V1 D5:同批解 DB 生效行。 */
  async resetAccountWindow(channelId: number, accountKey: string): Promise<boolean> {
    const { data } = await http.post<AccountWindowResetEnvelope>(
      endpoints.adminChannelAccountWindowReset(channelId),
      { account_key: accountKey },
    )
    return data.reset
  },

  /** HYDRARGYUM_V1 D5(令① / V-006):账号禁用窗列表(DB 生效行 + 本实例 TTL 窗)。 */
  async accountBlocks(signal?: AbortSignal): Promise<AccountBlocksEnvelope> {
    const { data } = await http.get<AccountBlocksEnvelope>(endpoints.adminAccountBlocks, { signal })
    return data
  },

  // ── 错误契约登记簿(HYDRARGYUM_V1 D6;令③)──
  /** 全量登记簿(码字典;含未生效行)+ 主责域闭集单源 */
  async errorRegistry(signal?: AbortSignal): Promise<ErrorRegistryEnvelope> {
    const { data } = await http.get<ErrorRegistryEnvelope>(endpoints.adminErrorRegistry, { signal })
    return data
  },
  /** 单码改写(局部;空串模板 = 清空回落既有渲染轨;写后热重建 ⇒ 下一请求即生效) */
  async updateErrorRegistry(
    code: string,
    patch: {
      message_template?: string
      allowed_sources?: string[]
      is_active?: boolean
    },
  ): Promise<void> {
    await http.patch(endpoints.adminErrorRegistryCode(code), patch)
  },

  // ── 归因规则(ADR-P3)──
  async errorRules(signal?: AbortSignal): Promise<ErrorRuleDto[]> {
    const { data } = await http.get<ErrorRulesEnvelope>(
      endpoints.adminErrorRules,
      { signal },
    )
    return data.items
  },
  async createErrorRule(body: {
    name?: string
    priority?: number
    match_status?: number | null
    match_code?: string | null
    match_keyword?: string | null
    failure_class: string
    is_active?: boolean
  }): Promise<ErrorRuleDto> {
    const { data } = await http.post<ErrorRuleEnvelope>(
      endpoints.adminErrorRules,
      body,
    )
    return data.error_rule
  },
  async updateErrorRule(
    id: number,
    body: {
      name?: string
      priority?: number
      match_status?: number | null
      match_code?: string | null
      match_keyword?: string | null
      failure_class: string
      is_active?: boolean
    },
  ): Promise<ErrorRuleDto> {
    const { data } = await http.patch<ErrorRuleEnvelope>(
      endpoints.adminErrorRule(id),
      body,
    )
    return data.error_rule
  },
  async deleteErrorRule(id: number): Promise<void> {
    await http.delete(endpoints.adminErrorRule(id))
  },
  /** 优先级拖拽重排(数组序 = priority 升序目标态) */
  async reorderErrorRules(orderedIds: number[]): Promise<number> {
    const { data } = await http.post<ErrorRulesReorderEnvelope>(
      endpoints.adminErrorRulesReorder,
      { ordered_ids: orderedIds },
    )
    return data.reordered
  },

  // ── 熔断与健康(D8;YTTRIUM D1.6 快照接入)──
  /** 全局腿熔断快照(调用方按渠道过滤);空 = 全部 Closed(健康) */
  async legHealth(signal?: AbortSignal): Promise<LegHealthRowDto[]> {
    const { data } = await http.get<LegHealthEnvelope>(endpoints.adminChannelsHealth, { signal })
    return data.legs ?? []
  },

  // ── 决策链(ADR-P6)──
  /** AC-RG6:按 request_id 回放完整决策链 */
  async replay(requestId: string, signal?: AbortSignal): Promise<RoutingDecisionDto[]> {
    const { data } = await http.get<RoutingDecisionsEnvelope>(
      endpoints.adminRoutingDecisionReplay(requestId),
      { signal },
    )
    return data.items
  },
}
