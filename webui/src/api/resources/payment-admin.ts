/**
 * BISMUTH_V1:`paymentAdminApi` —— 支付域管理面(通道治理/订单台账/通知尝试)。
 * 单实体写快照契约 `{provider:{…}}`(ATLAS D3);凭据明文只经 reveal 单实体轨。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type {
  AdminWithdrawalDto,
  AdminWithdrawalEnvelope,
  AdminWithdrawalsPageDto,
  PaymentDriverDto,
  PaymentDriversEnvelope,
  PaymentProbeEnvelope,
  PaymentSecretEnvelope,
  PaymentSettleEnvelope,
  PaymentProviderAdminDto,
  PaymentProviderEnvelope,
  PaymentProvidersAdminEnvelope,
  PaymentOrdersEnvelope,
  PaymentAttemptsEnvelope,
  MintRequestsEnvelope,
  MintRequestEnvelope,
  AdminWalletTransactionsEnvelope,
} from '../types'

export interface PaymentProviderInput {
  kind?: string
  name?: string
  api_base_url?: string
  pid?: string
  /** 留空 = 保留原密文(与发件池同规) */
  secret?: string
  /**
   * 非密文侧参数对象(微信 `{appid, serial_no}` / 支付宝 `{app_id}`)。
   * 币种/收款资产 = 通道级显式位(UNHEXTRIUM W5;白名单与 kind 约束在服务端)。
   */
  params?: Record<string, string>
  /** 商户/应用私钥 PEM;留空 = 保留原密文(与 `secret` 同规,TL-02 双列) */
  private_key?: string
  /** 结算法币 `usd`/`cny`(缺省 = gmpay/epay usd、wechat/alipay cny) */
  currency?: string
  /** 收款链/代币:必须同进同出(只填一个 = 服务端 400 `payment_invalid_asset`) */
  network?: string
  token?: string
  notify_allow_cidrs?: string
  enabled?: boolean
}

export const paymentAdminApi = {
  // ── SAMARIUM_V1 D8:支付驱动注册表(前端 kind 清单单源)──
  async drivers(signal?: AbortSignal): Promise<PaymentDriverDto[]> {
    const { data } = await http.get<PaymentDriversEnvelope>(
      '/api/v1/admin/payment-drivers',
      { signal },
    )
    return data.payment_drivers
  },
  async listProviders(signal?: AbortSignal): Promise<PaymentProviderAdminDto[]> {
    const { data } = await http.get<PaymentProvidersAdminEnvelope>('/api/v1/admin/payment-providers', { signal })
    return data.providers
  },
  async createProvider(input: PaymentProviderInput): Promise<PaymentProviderAdminDto> {
    const { data } = await http.post<PaymentProviderEnvelope>('/api/v1/admin/payment-providers', input)
    return data.provider
  },
  async updateProvider(id: number, input: PaymentProviderInput): Promise<PaymentProviderAdminDto> {
    const { data } = await http.patch<PaymentProviderEnvelope>(`/api/v1/admin/payment-providers/${id}`, input)
    return data.provider
  },
  async deleteProvider(id: number): Promise<void> {
    await http.delete(`/api/v1/admin/payment-providers/${id}`)
  },
  async revealProvider(id: number): Promise<PaymentSecretEnvelope> {
    const { data } = await http.post<PaymentSecretEnvelope>(`/api/v1/admin/payment-providers/${id}/reveal`)
    return data
  },
  async probeProvider(id: number): Promise<PaymentProbeEnvelope> {
    const { data } = await http.post<PaymentProbeEnvelope>(`/api/v1/admin/payment-providers/${id}/probe`)
    return data
  },
  async listOrders(page: number, pageSize: number, params: { status?: string; provider_id?: number; unsettled?: number } = {}, signal?: AbortSignal): Promise<PaymentOrdersEnvelope> {
    const qs = new URLSearchParams({ page: String(page), page_size: String(pageSize) })
    if (params.status) qs.set('status', params.status)
    if (params.provider_id) qs.set('provider_id', String(params.provider_id))
    if (params.unsettled) qs.set('unsettled', '1')
    const { data } = await http.get<PaymentOrdersEnvelope>(`/api/v1/admin/payment-orders?${qs}`, { signal })
    return data
  },
  async reconcile(id: number): Promise<PaymentSettleEnvelope> {
    const { data } = await http.post<PaymentSettleEnvelope>(`/api/v1/admin/payment-orders/${id}/reconcile`)
    return data
  },
  async settleManual(id: number, providerTradeNo: string, force: boolean): Promise<PaymentSettleEnvelope> {
    const { data } = await http.post<PaymentSettleEnvelope>(`/api/v1/admin/payment-orders/${id}/settle-manual`, { provider_trade_no: providerTradeNo, force })
    return data
  },
  async cancel(id: number): Promise<void> {
    await http.post(`/api/v1/admin/payment-orders/${id}/cancel`)
  },
  async listAttempts(page: number, pageSize: number, signal?: AbortSignal): Promise<PaymentAttemptsEnvelope> {
    const qs = new URLSearchParams({ page: String(page), page_size: String(pageSize) })
    const { data } = await http.get<PaymentAttemptsEnvelope>(`/api/v1/admin/payment-notify-attempts?${qs}`, { signal })
    return data
  },

  // ── FERRUM_V1 D7:提现处理队列(人工打款 MVP;状态机幂等)──
  async listWithdrawals(status: string | undefined, page: number, pageSize: number, signal?: AbortSignal): Promise<AdminWithdrawalsPageDto> {
    const qs = new URLSearchParams({ page: String(page), page_size: String(pageSize) })
    if (status) qs.set('status', status)
    const { data } = await http.get<AdminWithdrawalsPageDto>(`${endpoints.adminWithdrawals}?${qs}`, { signal })
    return data
  },
  /** 打款:空串 = 无凭证(线下转账回单号可选)。重复判定 409 `withdrawal_already_decided`。 */
  async payWithdrawal(id: number, pspRef: string): Promise<AdminWithdrawalDto> {
    const { data } = await http.post<AdminWithdrawalEnvelope>(
      endpoints.adminWithdrawalPay(id),
      { psp_ref: pspRef.trim() || undefined },
    )
    return data.withdrawal
  },
  /** 驳回:原因必填 1..=256(回显给用户);余额回滚在服务端单事务。 */
  async rejectWithdrawal(id: number, reason: string): Promise<AdminWithdrawalDto> {
    const { data } = await http.post<AdminWithdrawalEnvelope>(
      endpoints.adminWithdrawalReject(id),
      { reason },
    )
    return data.withdrawal
  },

  // ── LAWRENCIUM_V1 D8:铸币待批单(双人复核)──
  async listMintRequests(status: string | undefined, page: number, pageSize: number, signal?: AbortSignal): Promise<MintRequestsEnvelope> {
    const qs = new URLSearchParams({ page: String(page), page_size: String(pageSize) })
    if (status) qs.set('status', status)
    const { data } = await http.get<MintRequestsEnvelope>(`${endpoints.adminMintRequests}?${qs}`, { signal })
    return data
  },
  async approveMintRequest(id: number): Promise<MintRequestEnvelope> {
    const { data } = await http.post<MintRequestEnvelope>(endpoints.adminMintRequestApprove(id))
    return data
  },
  async rejectMintRequest(id: number): Promise<MintRequestEnvelope> {
    const { data } = await http.post<MintRequestEnvelope>(endpoints.adminMintRequestReject(id))
    return data
  },
  // ── 全站用户钱包流水(管理面)──
  async allWalletTransactions(params: { page?: number, pageSize?: number, kind?: string, q?: string } = {}): Promise<AdminWalletTransactionsEnvelope> {
    const qs = new URLSearchParams({
      page: String(params.page ?? 1),
      page_size: String(params.pageSize ?? 50),
    })
    if (params.kind) qs.set('kind', params.kind)
    if (params.q) qs.set('q', params.q)
    const { data } = await http.get<AdminWalletTransactionsEnvelope>(`${endpoints.adminWalletTransactions}?${qs}`)
    return data
  },
}
