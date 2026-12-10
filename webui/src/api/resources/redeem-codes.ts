/**
 * STACK_V1 SD-01:`redeemCodesApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { qs, boolRow } from '../lib/request'
import type { RedeemCodeDto, RedeemCodeStatsDto, RedeemCodeStatsEnvelope, RedeemCodesCreateDto, RedeemCodePageDto, RedeemCodeEnvelope, RedeemCodeRevealDto, RedeemCodeClaimsPageDto } from '../types'

export const redeemCodesApi = {

  // ── PRISM_V1 D6:兑换码管理 ──
  /** 批量生成(明码仅本响应一次性返回;count 1..=500,value USD > 0) */
  async createRedeemCodes(body: { count: number; value: number; max_uses?: number; memo?: string }): Promise<RedeemCodesCreateDto> {
    const { data } = await http.post<RedeemCodesCreateDto>(endpoints.adminRedeemCodes, body)
    return data
  },
  /** 分页列表(status = unused|used|inactive;缺省全部;遮蔽展示) */
  async redeemCodes(opts: { status?: 'unused' | 'used' | 'inactive'; page?: number; pageSize?: number; signal?: AbortSignal } = {}): Promise<RedeemCodePageDto> {
    const { status, page = 1, pageSize = 20, signal } = opts
    const { data } = await http.get<RedeemCodePageDto>(
      `${endpoints.adminRedeemCodes}${qs({ status, page, page_size: pageSize })}`, { signal },
    )
    return data
  },
  async redeemCodeStats(signal?: AbortSignal): Promise<RedeemCodeStatsDto> {
    const { data } = await http.get<RedeemCodeStatsEnvelope>(endpoints.adminRedeemCodesStats, { signal })
    return data.stats
  },
  /** CREST_V1 D2:启停(无限制,已核销亦可;快照契约) */
  async updateRedeemCode(id: number, isActive: boolean): Promise<RedeemCodeDto> {
    const { data } = await http.patch<RedeemCodeEnvelope>(endpoints.adminRedeemCode(id), { is_active: isActive })
    return boolRow(data.redeem_code)
  },
  /** CREST_V1 D2:删除(无限制;核销账目史保留于钱包流水) */
  async deleteRedeemCode(id: number): Promise<void> {
    await http.delete(endpoints.adminRedeemCode(id))
  },
  /** SPECTRUM_V1 D4:明文回看(5-5-5-5 分组;码为明文入库,admin 信任边界,与凭据/发件池 reveal 同口径) */
  async revealRedeemCode(id: number, signal?: AbortSignal): Promise<RedeemCodeRevealDto> {
    const { data } = await http.get<RedeemCodeRevealDto>(endpoints.adminRedeemCodeReveal(id), { signal })
    return data
  },
  /** WO-127 批4 U4-3(令⑯):单码全部核销记录(时间序正排;分页懒加载) */
  async redeemCodeClaims(id: number, page = 1, pageSize = 20, signal?: AbortSignal): Promise<RedeemCodeClaimsPageDto> {
    const { data } = await http.get<RedeemCodeClaimsPageDto>(
      `${endpoints.adminRedeemCodeClaims(id)}${qs({ page, page_size: pageSize })}`, { signal },
    )
    return data
  },
}
