/**
 * STACK_V1 SD-01:`ingressLinesApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { invalidateServerState, PUBLIC_CONFIG_QUERY_KEY } from '@/lib/query'
import type { BatchOp, BatchResult } from '../types'
import type { IngressLineDto, IngressLinesEnvelope, IngressLinesOrderEnvelope, IngressLineEnvelope } from '../types'

export const ingressLinesApi = {
  // ── CHROMA_V1 D4(业主要求④):对外线路登记(逐线启停;旧 settings 单键退役)──
  // ST-04:线路集是 `/api/v1/public/config.ingress_lines` 的来源 ⇒ 三个写面成功后统一发射
  // (写点在 SDK 定义侧,页面侧无从「忘记刷新」)
  async ingressLines(signal?: AbortSignal): Promise<IngressLineDto[]> {
    const { data } = await http.get<IngressLinesEnvelope>(endpoints.adminIngressLines, { signal })
    return data.lines
  },
  async createIngressLine(body: { origin: string, name?: string, note?: string }): Promise<IngressLineDto> {
    const { data } = await http.post<IngressLineEnvelope>(endpoints.adminIngressLines, body)
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
    return data.line
  },
  /** 单实体补丁(ATLAS D3 快照契约):缺省 = 保留;启停只发 {is_enabled} 一键 */
  async updateIngressLine(id: number, body: { origin?: string, is_enabled?: boolean, name?: string, note?: string }): Promise<IngressLineDto> {
    const { data } = await http.patch<IngressLineEnvelope>(endpoints.adminIngressLine(id), body)
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
    return data.line
  },
  /**
   * CHROMIUM_V1 D5(业主 R4「支持排序」):**全量重排**(`ids` = 现有序号的全排列)。
   * 不提供「单条挪一位」的增量 —— 增量在并发下要先读后写,两条请求会互相覆盖;
   * 全集一次事务写完,失败即整序不变。
   */
  async orderIngressLines(ids: number[]): Promise<IngressLineDto[]> {
    const { data } = await http.patch<IngressLinesOrderEnvelope>(endpoints.adminIngressLinesOrder, { ids })
    // 序变了 ⇒ 用户面 `/keys` 的 Base URL 次序随之变,必须同步公共配置
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
    return data.lines
  },
  async deleteIngressLine(id: number): Promise<void> {
    await http.delete(endpoints.adminIngressLine(id))
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
  },
  /** 原生批量启停/删除(集合语句;部分成功契约)。 */
  async batchIngressLines(ids: number[], op: BatchOp): Promise<BatchResult> {
    const { data } = await http.post<BatchResult>(endpoints.adminIngressLinesBatch, { ids, op })
    void invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
    return data
  },
}
