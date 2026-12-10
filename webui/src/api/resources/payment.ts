/**
 * BISMUTH_V1:`paymentApi` —— 支付域用户面(通道目录 / 充值单 / 单状态)。
 *
 * 金额纪律(V183/V196):客户端只表达意图(选通道/金额),`amount_usd` 由
 * 服务端按 settings 界 clamp。FERRUM_V1 D5:订阅直购腿物理退役,purpose 只剩 topup。
 * `idempotencyKey` **必传**(创建腿 201;双击 = 两笔待付单的防呆,SD-05 同法)。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type { PaymentTopupDto, PaymentTopupEnvelope, PaymentProviderDto, PaymentProvidersEnvelope, PaymentOrdersEnvelope } from '../types'

export interface PaymentOrderInput {
  provider_id: number
  purpose: 'topup'
  amount_usd: number
  name?: string
}

export const paymentApi = {
  async providers(signal?: AbortSignal): Promise<PaymentProviderDto[]> {
    const { data } = await http.get<PaymentProvidersEnvelope>(endpoints.paymentProviders, { signal })
    return data.providers
  },
  async createOrder(input: PaymentOrderInput, idempotencyKey: string): Promise<PaymentTopupDto> {
    const { data } = await http.post<PaymentTopupEnvelope>(
      endpoints.paymentOrders,
      input,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    )
    return data.topup
  },
  async order(topupNo: string, signal?: AbortSignal): Promise<PaymentTopupDto> {
    const { data } = await http.get<PaymentTopupEnvelope>(endpoints.paymentOrder(topupNo), { signal })
    return data.topup
  },
  /** WO-156:本人支付单列表(倒序分页,可按状态筛选)。 */
  async orders(
    params: { status?: string; page?: number; page_size?: number } = {},
    signal?: AbortSignal,
  ): Promise<PaymentOrdersEnvelope> {
    const { data } = await http.get<PaymentOrdersEnvelope>(endpoints.paymentOrders, { params, signal })
    return data
  },
  /** WO-156:本人取消待付单(幂等;已取消回 200 当前单)。 */
  async cancelOrder(topupNo: string): Promise<PaymentTopupDto> {
    const { data } = await http.post<PaymentTopupEnvelope>(
      endpoints.paymentOrderCancel(topupNo),
      undefined,
    )
    return data.topup
  },
}
