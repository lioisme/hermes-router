/**
 * OPAL_V1 D11:`clientWhitelistApi` —— 客户端身份白名单资源域(管理台
 * `console/client-whitelist` 页;排行榜客户端维身份的单一事实源)。
 *
 * 写后服务端**热重建注册表**(同 OAuthRegistry/senders 范式):改
 * `display_name` / `color` / UA 规则立即生效,无需重启;`restore` = 一键恢复
 * 内置种子(幂等,缺名补名不覆盖管理定制);`reclassify` = 按当前注册表全量
 * 重算存量 `call_logs.client_key`(幂等收敛,可选运维面)。快照契约 = 单实体
 * 写响应恰一顶层键 `item`(ATLAS_V1 D3),行级就地更新由页面消费。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { toBool } from '../lib/snapshot'
import type {
  ClientWhitelistBatchOpDto,
  ClientWhitelistEnvelope,
  ClientWhitelistItem,
  ClientWhitelistItemEnvelope,
  ClientWhitelistRestoreDto,
} from '../types'

/** 新建入参(name = 分类键;ua_pattern = `contains:`/`prefix:` 带前缀模式) */
export interface ClientWhitelistCreateInput {
  name: string
  display_name: string
  ua_pattern: string
  priority?: number
  color?: string | null
}

/** 编辑入参(全字段可选 = 单实体补丁;缺省保留,显式 null 清色) */
export interface ClientWhitelistPatchInput {
  display_name?: string
  ua_pattern?: string
  priority?: number
  color?: string | null
  is_active?: boolean
}

export const clientWhitelistApi = {
  async list(signal?: AbortSignal): Promise<ClientWhitelistItem[]> {
    const { data } = await http.get<ClientWhitelistEnvelope>(endpoints.adminClientWhitelist, { signal })
    return data.items.map(shape)
  },
  async create(input: ClientWhitelistCreateInput): Promise<ClientWhitelistItem> {
    const { data } = await http.post<ClientWhitelistItemEnvelope>(endpoints.adminClientWhitelist, input)
    return shape(data.item)
  },
  async update(id: number, patch: ClientWhitelistPatchInput): Promise<ClientWhitelistItem> {
    const { data } = await http.patch<ClientWhitelistItemEnvelope>(endpoints.adminClientWhitelistItem(id), patch)
    return shape(data.item)
  },
  async remove(id: number): Promise<void> {
    await http.delete(endpoints.adminClientWhitelistItem(id))
  },
  /** 一键恢复内置种子(幂等 upsert;返回本次补种数与重播数) */
  async restore(): Promise<ClientWhitelistRestoreDto> {
    const { data } = await http.post<ClientWhitelistRestoreDto>(endpoints.adminClientWhitelistRestore)
    return data
  },
  /** STRONTIUM_V1 D10:批量启停/删除(op ∈ enable|disable|delete;写后服务端热重建) */
  async batchOp(ids: number[], op: 'enable' | 'disable' | 'delete'): Promise<ClientWhitelistBatchOpDto> {
    const { data } = await http.post<ClientWhitelistBatchOpDto>(
      endpoints.adminClientWhitelistBatchOp,
      { ids, op },
    )
    return data
  },
}

function shape(dto: ClientWhitelistItem): ClientWhitelistItem {
  return { ...dto, is_active: toBool(dto.is_active), builtin: toBool(dto.builtin) }
}