/**
 * 营销/奖励域资源(WO-162 建域;WO-165 任务驱动化 + 门槛/投放)。
 * 信封 = `{object:'list', data, total, page, page_size}`(与后端逐字同形)。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { qs } from '../lib/request'
import type {
  MarketingDriverListDto,
  MarketingDriverManifestDto,
  QuotaCardPageDto,
  RewardBindingTokenDto,
  RewardCardDetailDto,
  RewardClaimPageDto,
  RewardDropClaimDto,
  RewardDropDto,
  RewardDropIdDto,
  RewardDropListDto,
  RewardDropPageDto,
  RewardDropWriteBody,
  RewardGateDto,
  RewardGateIdDto,
  RewardGatePageDto,
  RewardGateWriteBody,
  RewardItemDto,
  RewardItemIdDto,
  RewardItemPageDto,
  RewardItemWriteBody,
  RewardModelOptionDto,
  RewardModelOptionListDto,
  RewardTaskClaimDto,
  RewardTaskDto,
  RewardTaskIdDto,
  RewardTaskListDto,
  RewardTaskPageDto,
  RewardTaskWriteBody,
} from '../types'

interface RewardBatchItem { id: string, ok: boolean, error?: string }
interface RewardBatchResult { items: RewardBatchItem[], affected: number }

export const rewardsApi = {
  // ── 用户面 ──
  async tasks(signal?: AbortSignal): Promise<RewardTaskDto[]> {
    const { data } = await http.get<RewardTaskListDto>(endpoints.rewardTasks, { signal })
    return data.data
  },
  async claim(taskId: number): Promise<RewardTaskClaimDto> {
    const { data } = await http.post<RewardTaskClaimDto>(endpoints.rewardTaskClaim(taskId))
    return data
  },
  async drops(signal?: AbortSignal): Promise<RewardDropDto[]> {
    const { data } = await http.get<RewardDropListDto>(endpoints.rewardDrops, { signal })
    return data.data
  },
  async claimDrop(dropId: number): Promise<RewardDropClaimDto> {
    const { data } = await http.post<RewardDropClaimDto>(endpoints.rewardDropClaim(dropId))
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
  /** 本人 GitHub 绑定令牌回显(服务端 no-store + 审计) */
  async revealBindingToken(): Promise<string> {
    const { data } = await http.post<RewardBindingTokenDto>(endpoints.rewardBindingTokenReveal)
    return data.token
  },

  // ── 管理面:条件驱动 manifest(单一注册表) ──
  async conditionDrivers(signal?: AbortSignal): Promise<MarketingDriverManifestDto[]> {
    const { data } = await http.get<MarketingDriverListDto>(endpoints.adminRewardConditionDrivers, { signal })
    return data.data
  },
  /** WO-166 令③:管理面四域批量启停/软删(逐项诚实回执)。 */
  async batch(
    kind: 'tasks' | 'items' | 'gates' | 'drops',
    ids: number[],
    op: 'enable' | 'disable' | 'delete',
  ): Promise<RewardBatchResult> {
    const base = endpoints.adminRewardTasks.replace(/\/tasks$/, '')
    const { data } = await http.post<RewardBatchResult>(
      `${base}/${kind}/batch`,
      { ids, op },
    )
    return data
  },

  // ── 管理面:任务 ──
  async adminTasks(page = 1, pageSize = 20, signal?: AbortSignal, q?: string): Promise<RewardTaskPageDto> {
    const { data } = await http.get<RewardTaskPageDto>(
      `${endpoints.adminRewardTasks}${qs({ page, page_size: pageSize, q })}`,
      { signal },
    )
    return data
  },
  async createTask(body: RewardTaskWriteBody): Promise<number> {
    const { data } = await http.post<RewardTaskIdDto>(endpoints.adminRewardTasks, body)
    return data.task.id
  },
  async updateTask(id: number, body: RewardTaskWriteBody): Promise<void> {
    await http.patch(endpoints.adminRewardTask(id), body)
  },
  async deleteTask(id: number): Promise<void> {
    await http.delete(endpoints.adminRewardTask(id))
  },

  // ── 管理面:奖励项 ──
  async adminItems(page = 1, pageSize = 50, signal?: AbortSignal, q?: string): Promise<RewardItemPageDto> {
    const { data } = await http.get<RewardItemPageDto>(
      `${endpoints.adminRewardItems}${qs({ page, page_size: pageSize, q })}`,
      { signal },
    )
    return data
  },
  async createItem(body: RewardItemWriteBody): Promise<number> {
    const { data } = await http.post<RewardItemIdDto>(endpoints.adminRewardItems, body)
    return data.item.id
  },
  async updateItem(id: number, body: RewardItemWriteBody): Promise<void> {
    await http.patch(endpoints.adminRewardItem(id), body)
  },
  async deleteItem(id: number): Promise<void> {
    await http.delete(endpoints.adminRewardItem(id))
  },

  // ── 管理面:门槛 ──
  async adminGates(page = 1, pageSize = 50, signal?: AbortSignal, q?: string): Promise<RewardGatePageDto> {
    const { data } = await http.get<RewardGatePageDto>(
      `${endpoints.adminRewardGates}${qs({ page, page_size: pageSize, q })}`,
      { signal },
    )
    return data
  },
  async createGate(body: RewardGateWriteBody): Promise<number> {
    const { data } = await http.post<RewardGateIdDto>(endpoints.adminRewardGates, body)
    return data.gate.id
  },
  async updateGate(id: number, body: RewardGateWriteBody): Promise<void> {
    await http.patch(endpoints.adminRewardGate(id), body)
  },
  async deleteGate(id: number): Promise<void> {
    await http.delete(endpoints.adminRewardGate(id))
  },

  // ── 管理面:投放 ──
  async adminDrops(page = 1, pageSize = 20, signal?: AbortSignal, q?: string): Promise<RewardDropPageDto> {
    const { data } = await http.get<RewardDropPageDto>(
      `${endpoints.adminRewardDrops}${qs({ page, page_size: pageSize, q })}`,
      { signal },
    )
    return data
  },
  async createDrop(body: RewardDropWriteBody): Promise<number> {
    const { data } = await http.post<RewardDropIdDto>(endpoints.adminRewardDrops, body)
    return data.drop.id
  },
  async updateDrop(id: number, body: RewardDropWriteBody): Promise<void> {
    await http.patch(endpoints.adminRewardDrop(id), body)
  },
  async deleteDrop(id: number): Promise<void> {
    await http.delete(endpoints.adminRewardDrop(id))
  },

  // ── 管理面:选项/台账 ──
  async modelOptions(signal?: AbortSignal): Promise<RewardModelOptionDto[]> {
    const { data } = await http.get<RewardModelOptionListDto>(endpoints.adminRewardModelOptions, { signal })
    return data.data
  },
  async adminClaims(page = 1, pageSize = 20, signal?: AbortSignal): Promise<RewardClaimPageDto> {
    const { data } = await http.get<RewardClaimPageDto>(
      `${endpoints.adminRewardClaims}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },
  async adminCards(page = 1, pageSize = 20, signal?: AbortSignal): Promise<QuotaCardPageDto> {
    const { data } = await http.get<QuotaCardPageDto>(
      `${endpoints.adminRewardCards}${qs({ page, page_size: pageSize })}`,
      { signal },
    )
    return data
  },
}

export type { RewardGateDto, RewardItemDto }
