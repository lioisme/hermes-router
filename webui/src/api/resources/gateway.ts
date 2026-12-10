/**
 * STACK_V1 SD-01:`gatewayApi` —— /v1 调用方面:模型目录、用量、钱包、额度窗
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type { LogEnvelope} from '../lib/request';
import { qs, toPaged } from '../lib/request'
import type {
  WalletTransactionsPage,
  CallLogDto,
  CallMatchesDto,
  UsageSummary,
  UsageSummaryEnvelope,
  GatewayModel,
  Paged,
  UsageDaily,
  UsageSeries,
  UsageModelSeries,
  UsageRange,
  UsageLogsFilters,
  GatewayModelsDto,
  CatalogModelsDto,
  WalletBalanceDto,
  WalletRedeemDto,
  AnalyticsRankings,
  AnalyticsGranularity,
  AnalyticsRankMetric,
  WithdrawalDto,
  WithdrawalEnvelope,
  WithdrawalsPageDto,
} from '../types'

export const gatewayApi = {
  async models(signal?: AbortSignal): Promise<GatewayModel[]> {
    const { data } = await http.get<GatewayModelsDto>(endpoints.gatewayModels, { signal })
    return data.data
  },
  /**
   * 模型目录富化行(价格 / 倍率 / 可用率 / 成功率)。
   * ASTATINE_V1 D9：`view='selectable'` = 当前可服务集，且服务端剥离
   * `availability`/`status` —— 调试台/消费角色不得感知平台是否已映射上游。
   */
  async catalogModels(opts: { view?: 'platform' | 'selectable', window_hours?: number, signal?: AbortSignal } = {}): Promise<CatalogModelsDto> {
    // UNTRIPENTIUM(133次令⑤):`window_hours` = 按请求指标时间窗(1..=2160;
    // 缺省不落参 = 服务端设置键缺省 3h)。
    const params: Record<string, unknown> = {}
    if (opts.view) params.view = opts.view
    if (opts.window_hours != null) params.window_hours = opts.window_hours
    const { data } = await http.get<CatalogModelsDto>(
      `${endpoints.gatewayCatalogModels}${qs(params)}`,
      { signal: opts.signal },
    )
    return data
  },
  async usageLogs(filters: UsageLogsFilters, signal?: AbortSignal): Promise<Paged<CallLogDto>> {
    const { data } = await http.get<LogEnvelope>(
      `${endpoints.gatewayUsageLogs}${qs(filters)}`,
      { signal },
    )
    return toPaged(data)
  },
  /** MOSCOVIUM_V1 D5(令①):本人请求撮合轨迹(详情抽屉懒取) */
  async usageMatches(requestId: string, signal?: AbortSignal): Promise<CallMatchesDto> {
    const { data } = await http.get<CallMatchesDto>(
      endpoints.gatewayUsageMatches(requestId),
      { signal },
    )
    return data
  },
  async usageSummary(signal?: AbortSignal): Promise<UsageSummary | UsageSummaryEnvelope> {
    const { data } = await http.get<UsageSummary>(endpoints.gatewayUsageSummary, { signal })
    return data
  },
  /** 日粒度用量明细(PORTAL_V1 §8.1;缺省近 30 天,含区间合计) */
  async usageDaily(range: UsageRange = {}, signal?: AbortSignal): Promise<UsageDaily> {
    const { data } = await http.get<UsageDaily>(
      `${endpoints.gatewayUsageDaily}${qs(range)}`,
      { signal },
    )
    return data
  },
  /** 汇总(可选区间;缺省全期,D9) */
  async usageSummaryRange(range: UsageRange = {}, signal?: AbortSignal): Promise<UsageSummary | UsageSummaryEnvelope> {
    const { data } = await http.get<UsageSummary>(
      `${endpoints.gatewayUsageSummary}${qs(range)}`,
      { signal },
    )
    return data
  },
  /** 趋势序列新形态(granularity=day|hour;今天=hour,PORTAL_V1 §8.5) */
  async usageSeries(
    range: UsageRange & { granularity: 'day' | 'hour'; groupBy?: 'model' },
    signal?: AbortSignal,
  ): Promise<UsageSeries | UsageModelSeries> {
    const { data } = await http.get<UsageSeries>(
      `${endpoints.gatewayUsageTimeseries}${qs(range)}`,
      { signal },
    )
    return data
  },

  // ── AURUM_V1 D3:钱包(仅 JWT;金额 USD 十进制)──
  async wallet(signal?: AbortSignal): Promise<WalletBalanceDto> {
    const { data } = await http.get<WalletBalanceDto>(endpoints.wallet, { signal })
    return data
  },
  async walletTransactions(page = 1, pageSize = 20, signal?: AbortSignal): Promise<WalletTransactionsPage> {
    const { data } = await http.get<WalletTransactionsPage>(
      `${endpoints.walletTransactions}${qs({ page, page_size: pageSize })}`, { signal },
    )
    return data
  },
  /** PRISM_V1 D6:兑换码核销(事务内条件核销 + 入账;稳定 code redeem_invalid/used/inactive)。
   *  STACK_V1 SD-05 **刻意不发 Idempotency-Key**:一枚码只可能被核销一次(条件 UPDATE
   *  守卫 ⇒ 重发即 409 redeem_used),重复入账在数据层已不可达,幂等键无对象可护。 */
  async walletRedeem(code: string): Promise<WalletRedeemDto> {
    const { data } = await http.post<WalletRedeemDto>(endpoints.walletRedeem, { code })
    return data
  },
  // ── FERRUM_V1 D7:提现(仅 JWT;人工打款 MVP)──
  /** 申请提现(USD 十进制;余额扣减 + 单活动单)。409 `withdrawal_active_exists`。 */
  async requestWithdrawal(amount: number, idempotencyKey: string): Promise<WithdrawalDto> {
    const { data } = await http.post<WithdrawalEnvelope>(
      endpoints.walletWithdrawals,
      { amount },
      { headers: { 'Idempotency-Key': idempotencyKey } },
    )
    return data.withdrawal
  },
  /** 本人提现单分页(时间倒序;越权详情 = 404)。 */
  async withdrawals(page = 1, pageSize = 20, signal?: AbortSignal): Promise<WithdrawalsPageDto> {
    const { data } = await http.get<WithdrawalsPageDto>(
      `${endpoints.walletWithdrawals}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },
  /** 本人单详情(路径段身份;foreign = 404)。 */
  async withdrawal(id: number, signal?: AbortSignal): Promise<WithdrawalDto> {
    const { data } = await http.get<WithdrawalEnvelope>(
      `${endpoints.walletWithdrawals}/${id}`,
      { signal },
    )
    return data.withdrawal
  },

  // ── TECHNETIUM_V1:公开排行榜(三维一次并出;总闸关 = 403 analytics_disabled;
  //    per-user 节流 = 429 rate_limit_exceeded + Retry-After)──
  /** 口径(名次/榜长/两级占比)全部服务端直出;tz 日程由调用方经 `lib/usage` 上送 */
  async analyticsRankings(
    opts: {
      granularity?: AnalyticsGranularity
      metric?: AnalyticsRankMetric
      from?: number
      to?: number
      tz_offset_minutes?: number
      tz_transitions?: string
    } = {},
    signal?: AbortSignal,
  ): Promise<AnalyticsRankings> {
    const { data } = await http.get<AnalyticsRankings>(
      `${endpoints.analyticsRankings}${qs(opts)}`,
      { signal },
    )
    return data
  },
}
