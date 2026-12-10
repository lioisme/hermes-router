/**
 * UNQUADUNIUM_V1 令④:`emailDomainRulesApi` —— 邮箱域名识别规则资源域。
 *
 * 识别语义与客户端/模型厂商同构:**只做规则匹配**,不拥有域名清单;清单 = 数据。
 * wire 契约 `match_pattern` = `exact:a.com|b.com` / `suffix:edu.cn` /
 * `contains:mail.`,`,` 分段可混模式。
 * 统计(`/api/v1/admin/mail/email-domain-stats`)每次按 priority 序现场匹配 ⇒ 写后立即生效。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { toBool } from '../lib/snapshot'
import type {
  EmailDomainRuleItem,
  EmailDomainRuleItemEnvelope,
  EmailDomainRuleRestoreDto,
  EmailDomainRulesBatchOpDto,
  EmailDomainRulesEnvelope,
} from '../types'

export interface EmailDomainRuleCreateInput {
  name: string
  display_name: string
  match_pattern: string
  priority?: number
  color?: string | null
}

export interface EmailDomainRulePatchInput {
  display_name?: string
  match_pattern?: string
  priority?: number
  color?: string | null
  is_active?: boolean
}

export const emailDomainRulesApi = {
  async list(signal?: AbortSignal): Promise<EmailDomainRuleItem[]> {
    const { data } = await http.get<EmailDomainRulesEnvelope>(endpoints.adminEmailDomainRules, { signal })
    return data.items.map(shape)
  },
  async create(input: EmailDomainRuleCreateInput): Promise<EmailDomainRuleItem> {
    const { data } = await http.post<EmailDomainRuleItemEnvelope>(endpoints.adminEmailDomainRules, input)
    return shape(data.item)
  },
  async update(id: number, patch: EmailDomainRulePatchInput): Promise<EmailDomainRuleItem> {
    const { data } = await http.patch<EmailDomainRuleItemEnvelope>(endpoints.adminEmailDomainRuleItem(id), patch)
    return shape(data.item)
  },
  async remove(id: number): Promise<void> {
    await http.delete(endpoints.adminEmailDomainRuleItem(id))
  },
  async batchOp(ids: number[], op: 'enable' | 'disable' | 'delete'): Promise<EmailDomainRulesBatchOpDto> {
    const { data } = await http.post<EmailDomainRulesBatchOpDto>(
      endpoints.adminEmailDomainRulesBatchOp,
      { ids, op },
    )
    return data
  },
  /** 补种内置规则(缺名补名;不覆盖定制) */
  async restore(): Promise<EmailDomainRuleRestoreDto> {
    const { data } = await http.post<EmailDomainRuleRestoreDto>(endpoints.adminEmailDomainRulesRestore, {})
    return data
  },
}

function shape(dto: EmailDomainRuleItem): EmailDomainRuleItem {
  return { ...dto, is_active: toBool(dto.is_active), builtin: toBool(dto.builtin) }
}
