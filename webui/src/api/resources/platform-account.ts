/**
 * 平台账户财务面资源（AURUM_V2 D3；FERRUM_V1 D6/VS-34a 改判）。
 *
 * 语义：本实例唯一财务交易对手（账本科目集合），不是上游连接。
 * 管理端只读概览/流水 —— 结算命令随 D6「实时结算」整体退役
 * （`/producers` 与 `/settlements` 端点已从后端移除，前端同步删除）。
 *
 * VS-34a：响应形状一律具名住 `api/types.ts`（调用点禁内联字面量）。
 */
import { http } from '../http'
import { qs } from '../lib/request'
import type {
  AdminWalletTransactionsEnvelope,
  PlatformAccountSummary,
  PlatformTransactionsEnvelope,
  PlatformWalletView,
} from '../types'

export const platformAccountApi = {
  /** UNTRINILIUM_V1 D3(令⑤)建;UNTRITRIUM 批2 Q2 改名:交易流水分页(可选类型等值 / 用户名模糊)。 */
  async allTransactions(params: { page?: number, pageSize?: number, kind?: string, q?: string } = {}): Promise<AdminWalletTransactionsEnvelope> {
    const { data } = await http.get<AdminWalletTransactionsEnvelope>(
      `/api/v1/admin/wallet/transactions${qs({
        page: params.page ?? 1,
        page_size: params.pageSize ?? 50,
        kind: params.kind || undefined,
        q: params.q || undefined,
      })}`,
    )
    return data
  },
  async summary(): Promise<PlatformAccountSummary> {
    const { data } = await http.get<PlatformAccountSummary>('/api/v1/admin/platform-account/summary')
    return data
  },
  async transactions(page = 1, pageSize = 50): Promise<PlatformTransactionsEnvelope> {
    const { data } = await http.get<PlatformTransactionsEnvelope>(
      `/api/v1/admin/platform-account/transactions${qs({ page, page_size: pageSize })}`,
    )
    return data
  },
  // RUTHERFORDIUM D4(RT-C10,令④):平台账户(标准钱包)
  async wallet(): Promise<PlatformWalletView> {
    const { data } = await http.get<PlatformWalletView>('/api/v1/admin/platform-wallet?page_size=20')
    return data
  },
  async inject(amountMicros: number, memo: string): Promise<{ ok: boolean, balance: number }> {
    const { data } = await http.post('/api/v1/admin/platform-wallet/inject', {
      amount_micros: amountMicros,
      memo,
    })
    return data
  },
  async setNegativeLimit(negativeLimitMicros: number): Promise<{ ok: boolean }> {
    const { data } = await http.patch('/api/v1/admin/platform-wallet/negative-limit', {
      negative_limit_micros: negativeLimitMicros,
    })
    return data
  },
}
