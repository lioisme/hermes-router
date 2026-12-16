/**
 * Promotion / marketing resources (2026-12-13): gifts, tasks, activities and
 * gift codes. Envelope = `{object:'list', data, total, page, page_size}`.
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { qs } from '../lib/request'
import type {
  GiftCodeBatchCreateBody,
  GiftCodeBatchCreateDto,
  GiftCodeBatchPageDto,
  GiftCodeClaimPageDto,
  GiftCodeItemPageDto,
  GiftCodeRevealDto,
  GiftPageDto,
  GiftWriteBody,
  MarketingActivityPageDto,
  MarketingActivityWriteBody,
  MarketingClaimPageDto,
  MarketingDriverListDto,
  MarketingDriverManifestDto,
  MarketingTaskPageDto,
  MarketingTaskWriteBody,
  QuotaCardPageDto,
  RewardActivityClaimDto,
  RewardActivityDto,
  RewardActivityListDto,
  RewardBatchResultDto,
  RewardBindingTokenDto,
  RewardCardDetailDto,
  RewardCodeRedeemResultDto,
  RewardIssuePageDto,
  RewardModelOptionDto,
  RewardModelOptionListDto,
} from '../types'

export const rewardsApi = {
  // ── User surface ──
  async activities(signal?: AbortSignal): Promise<RewardActivityDto[]> {
    const { data } = await http.get<RewardActivityListDto>(endpoints.rewardActivities, { signal })
    return data.data
  },
  async claimActivity(activityId: number): Promise<RewardActivityClaimDto> {
    const { data } = await http.post<RewardActivityClaimDto>(endpoints.rewardActivityClaim(activityId))
    return data
  },
  async cards(page = 1, pageSize = 20, signal?: AbortSignal): Promise<QuotaCardPageDto> {
    const { data } = await http.get<QuotaCardPageDto>(
      `${endpoints.rewardCards}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },
  async card(id: number, signal?: AbortSignal): Promise<RewardCardDetailDto> {
    const { data } = await http.get<RewardCardDetailDto>(endpoints.rewardCard(id), { signal })
    return data
  },
  async issues(page = 1, pageSize = 20, signal?: AbortSignal): Promise<RewardIssuePageDto> {
    const { data } = await http.get<RewardIssuePageDto>(
      `${endpoints.rewardIssues}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },
  async redeemCode(code: string): Promise<RewardCodeRedeemResultDto> {
    const { data } = await http.post<RewardCodeRedeemResultDto>(endpoints.rewardCodeRedeem, { code })
    return data
  },
  /** GitHub binding token reveal (no-store + audit on the server). */
  async revealBindingToken(): Promise<string> {
    const { data } = await http.post<RewardBindingTokenDto>(endpoints.rewardBindingTokenReveal)
    return data.token
  },

  // ── Admin: condition drivers / options ──
  async conditionDrivers(signal?: AbortSignal): Promise<MarketingDriverManifestDto[]> {
    const { data } = await http.get<MarketingDriverListDto>(endpoints.adminMarketingConditionDrivers, { signal })
    return data.data
  },
  async modelOptions(signal?: AbortSignal): Promise<RewardModelOptionDto[]> {
    const { data } = await http.get<RewardModelOptionListDto>(endpoints.adminMarketingModelOptions, { signal })
    return data.data
  },
  /** Partial-success batch for gifts/tasks/activities (enable|disable|delete). */
  async batch(
    kind: 'gifts' | 'tasks' | 'activities',
    ids: number[],
    op: 'enable' | 'disable' | 'delete',
  ): Promise<RewardBatchResultDto> {
    const { data } = await http.post<RewardBatchResultDto>(
      `${endpoints.adminMarketingGifts.replace(/\/gifts$/, '')}/${kind}/batch`,
      { ids, op },
    )
    return data
  },

  // ── Admin: gifts ──
  async adminGifts(page = 1, pageSize = 20, signal?: AbortSignal, q?: string, kind?: string): Promise<GiftPageDto> {
    const { data } = await http.get<GiftPageDto>(
      `${endpoints.adminMarketingGifts}${qs({ page, page_size: pageSize, q, kind })}`,
      { signal },
    )
    return data
  },
  async createGift(body: GiftWriteBody): Promise<number> {
    const { data } = await http.post<{ id: number }>(endpoints.adminMarketingGifts, body)
    return data.id
  },
  async updateGift(id: number, body: GiftWriteBody): Promise<void> {
    await http.patch(endpoints.adminMarketingGift(id), body)
  },
  async deleteGift(id: number): Promise<void> {
    await http.delete(endpoints.adminMarketingGift(id))
  },

  // ── Admin: tasks ──
  async adminTasks(page = 1, pageSize = 20, signal?: AbortSignal, q?: string, kind?: string): Promise<MarketingTaskPageDto> {
    const { data } = await http.get<MarketingTaskPageDto>(
      `${endpoints.adminMarketingTasks}${qs({ page, page_size: pageSize, q, kind })}`,
      { signal },
    )
    return data
  },
  async createTask(body: MarketingTaskWriteBody): Promise<number> {
    const { data } = await http.post<{ id: number }>(endpoints.adminMarketingTasks, body)
    return data.id
  },
  async updateTask(id: number, body: MarketingTaskWriteBody): Promise<void> {
    await http.patch(endpoints.adminMarketingTask(id), body)
  },
  async deleteTask(id: number): Promise<void> {
    await http.delete(endpoints.adminMarketingTask(id))
  },

  // ── Admin: activities ──
  async adminActivities(page = 1, pageSize = 20, signal?: AbortSignal, q?: string, giftId?: number): Promise<MarketingActivityPageDto> {
    const { data } = await http.get<MarketingActivityPageDto>(
      `${endpoints.adminMarketingActivities}${qs({ page, page_size: pageSize, q, gift_id: giftId })}`,
      { signal },
    )
    return data
  },
  async createActivity(body: MarketingActivityWriteBody): Promise<number> {
    const { data } = await http.post<{ id: number }>(endpoints.adminMarketingActivities, body)
    return data.id
  },
  async updateActivity(id: number, body: MarketingActivityWriteBody): Promise<void> {
    await http.patch(endpoints.adminMarketingActivity(id), body)
  },
  async deleteActivity(id: number): Promise<void> {
    await http.delete(endpoints.adminMarketingActivity(id))
  },

  // ── Admin: gift-code batches / items ──
  async adminCodeBatches(page = 1, pageSize = 20, signal?: AbortSignal, q?: string, isActive?: boolean): Promise<GiftCodeBatchPageDto> {
    const { data } = await http.get<GiftCodeBatchPageDto>(
      `${endpoints.adminMarketingCodes}${qs({ page, page_size: pageSize, q, is_active: isActive })}`,
      { signal },
    )
    return data
  },
  /** Plaintext codes are returned only in this create response. */
  async createCodeBatch(body: GiftCodeBatchCreateBody): Promise<GiftCodeBatchCreateDto> {
    const { data } = await http.post<GiftCodeBatchCreateDto>(endpoints.adminMarketingCodes, body)
    return data
  },
  async updateCodeBatch(id: number, isActive: boolean): Promise<void> {
    await http.patch(endpoints.adminMarketingCode(id), { is_active: isActive })
  },
  async deleteCodeBatch(id: number): Promise<void> {
    await http.delete(endpoints.adminMarketingCode(id))
  },
  async codeItems(batchId: number, page = 1, pageSize = 20, signal?: AbortSignal): Promise<GiftCodeItemPageDto> {
    const { data } = await http.get<GiftCodeItemPageDto>(
      `${endpoints.adminMarketingCodeItems(batchId)}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },
  async revealCode(itemId: number): Promise<GiftCodeRevealDto> {
    const { data } = await http.get<GiftCodeRevealDto>(endpoints.adminMarketingCodeItemReveal(itemId))
    return data
  },
  async codeClaims(itemId: number, page = 1, pageSize = 20, signal?: AbortSignal): Promise<GiftCodeClaimPageDto> {
    const { data } = await http.get<GiftCodeClaimPageDto>(
      `${endpoints.adminMarketingCodeItemClaims(itemId)}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },

  // ── Admin: ledgers ──
  async adminClaims(page = 1, pageSize = 20, signal?: AbortSignal): Promise<MarketingClaimPageDto> {
    const { data } = await http.get<MarketingClaimPageDto>(
      `${endpoints.adminMarketingClaims}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },
  async adminCards(page = 1, pageSize = 20, signal?: AbortSignal): Promise<QuotaCardPageDto> {
    const { data } = await http.get<QuotaCardPageDto>(
      `${endpoints.adminMarketingCards}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },
}
