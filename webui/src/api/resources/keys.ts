/**
 * STACK_V1 SD-01:`keysApi` —— /v1/keys 本人 API 密钥
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { boolRows, boolRow } from '../lib/request'
import type { ApiKeyDto, ApiKeyRevealDto, ApiKeysPage, CreatedApiKey, ApiKeyEnvelope, CreatedKeyEnvelope, ApiKeyBatchResult } from '../types'

export const keysApi = {
  async list(signal?: AbortSignal): Promise<ApiKeysPage> {
    const { data } = await http.get<ApiKeysPage>(endpoints.keys, { signal })
    return { ...data, keys: boolRows(data.keys) }
  },
  /** 创建密钥；完整 sk- 仅本响应一次性返回（列表行此后只有掩码轨，V65） */
  async create(name: string): Promise<CreatedApiKey> {
    const { data } = await http.post<CreatedKeyEnvelope>(endpoints.keys, { name })
    return data.key
  },
  /**
   * OSMIUM_V1 D2(业主要求②):单实体按需回看完整明文。
   * 消费面在 RHODIUM D6 曾退役(当时列表直显),本令随掩码一并恢复 ——
   * 端点语义从未变过(本人域、主密钥缺失 503 fail-closed、非本人 404 防枚举)。
   */
  async reveal(id: number, signal?: AbortSignal): Promise<string> {
    const { data } = await http.get<ApiKeyRevealDto>(endpoints.keyReveal(id), { signal })
    return data.key
  },
  /** 启停(RECTIFY_V1 D5):停用后网关 401 api_key_disabled;
   * ATLAS_V1 D3 + TY-03:响应 = `{ key: 快照 }`,键由类型钉死(不再猜键) */
  async setStatus(id: number, is_active: boolean): Promise<ApiKeyDto> {
    const { data } = await http.patch<ApiKeyEnvelope>(endpoints.key(id), { is_active })
    return boolRow(data.key)
  },
  /** 改名(RECTIFY_V3 D1:技术上可编辑的值一律可编辑);快照契约同上 */
  async rename(id: number, name: string): Promise<ApiKeyDto> {
    const { data } = await http.patch<ApiKeyEnvelope>(endpoints.key(id), { name })
    return boolRow(data.key)
  },
  /** 硬删(RECTIFY_V1 D5);不存在/非本人 → 404 */
  async remove(id: number): Promise<void> {
    await http.delete(endpoints.key(id))
  },
  /** WO-120 令④:批量删除(多选管理;属主谓词在服务端) */
  async batchDelete(ids: number[]): Promise<ApiKeyBatchResult> {
    const { data } = await http.post<ApiKeyBatchResult>(
      endpoints.keysBatch,
      { action: 'delete', ids },
    )
    return data
  },
}
