/**
 * YTTERBIUM_V1 D3(第六十八次业主令③):`modelVendorRulesApi` —— 模型厂商识别
 * 规则资源域(管理台 `console/model-vendor-rules` 页;识别引擎的可热改注册表层)。
 *
 * 令③「实现模型厂商识别功能,像客户端识别功能一样;每个模型厂商都支持匹配哪些
 * 模型关键字」—— 引擎(`shared::modelvendor` 归一化链 + 锚定互斥模式表 + 1003
 * 条黄金语料)早已在役,缺的是与 `client_whitelist` 对等的 **DB 注册表层**。
 * 本资源域即该层的调用面。
 *
 * 与 `clientWhitelistApi` 的形态差异(引擎语义不同,不是风格分叉):
 * * `match_pattern` 契约 = `starts:<needle1>[|<needle2>…]`(归一化串**起点**锚定)
 *   / `dot:<needle>`(**任一点段**起点锚定,bedrock 虚线 ARN 形态);
 *   `,` 分段支持同键混合锚定(编译期 `anthropic` 键 = Starts:"claude" + Dot:"anthropic");
 * * 无 `restore` 端点:内置种子由 `db_init` 首启种入(`builtin_seed()` 从编译期
 *   `PATTERNS` 折叠);WO-120 令⑦后内置 = **普通数据** —— 可改名/停用/删除,
 *   无拒删闸、无重启复活(种子只在空表首启一次);
 * * WO-166 令⑥:新增 `restore`(缺名补名,不覆盖管理员定制;写后热重建注册表)。
 * * 写后由服务端热重建注册表快照(统计读取即生效),前端无需额外归因动作。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { toBool } from '../lib/snapshot'
import type {
  ModelVendorRuleItem,
  ModelVendorRuleItemEnvelope,
  ModelVendorRulesBatchOpDto,
  ModelVendorRulesEnvelope,
} from '../types'

/** 新建入参(name = 分类键;match_pattern 为带 mode 前缀的锚定模式串) */
export interface ModelVendorRuleCreateInput {
  name: string
  display_name: string
  match_pattern: string
  priority?: number
  color?: string | null
}

/** 编辑入参(全字段可选 = 单实体补丁;缺省保留,显式 null 清色) */
export interface ModelVendorRulePatchInput {
  display_name?: string
  match_pattern?: string
  priority?: number
  color?: string | null
  is_active?: boolean
}

interface RestoreResult { created: number, restored: number }

export const modelVendorRulesApi = {
  async list(signal?: AbortSignal): Promise<ModelVendorRuleItem[]> {
    const { data } = await http.get<ModelVendorRulesEnvelope>(endpoints.adminModelVendorRules, { signal })
    return data.items.map(shape)
  },
  async create(input: ModelVendorRuleCreateInput): Promise<ModelVendorRuleItem> {
    const { data } = await http.post<ModelVendorRuleItemEnvelope>(endpoints.adminModelVendorRules, input)
    return shape(data.item)
  },
  async update(id: number, patch: ModelVendorRulePatchInput): Promise<ModelVendorRuleItem> {
    const { data } = await http.patch<ModelVendorRuleItemEnvelope>(endpoints.adminModelVendorRuleItem(id), patch)
    return shape(data.item)
  },
  async remove(id: number): Promise<void> {
    await http.delete(endpoints.adminModelVendorRuleItem(id))
  },
  /** BROMINE_V1 D7(令⑧):批量启停/删除;WO-120 令⑦后内置行无拒删闸(逐项诚实回执)。 */
  async batchOp(ids: number[], op: 'enable' | 'disable' | 'delete'): Promise<ModelVendorRulesBatchOpDto> {
    const { data } = await http.post<ModelVendorRulesBatchOpDto>(
      endpoints.adminModelVendorRulesBatchOp,
      { ids, op },
    )
    return data
  },
  /** WO-166 令⑥:恢复内置(缺名补名;已存在/已改名不覆盖)。 */
  async restore(): Promise<{ created: number }> {
    const { data } = await http.post<RestoreResult>(
      endpoints.adminModelVendorRulesRestore,
    )
    return { created: data.created }
  },

}

function shape(dto: ModelVendorRuleItem): ModelVendorRuleItem {
  return { ...dto, is_active: toBool(dto.is_active), builtin: toBool(dto.builtin) }
}
