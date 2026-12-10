/**
 * 营销域端点常量(WO-162 建域;WO-165 任务驱动化 + 门槛/投放)。
 *
 * 用户面:任务、投放、额度卡、GitHub 令牌回显;
 * 管理面:任务、奖励项、门槛、投放 CRUD + 驱动 manifest + 领取记录、已发卡。
 */
export const rewardsEndpoints = {
  // 用户面(仅 JWT)
  rewardTasks: '/api/v1/rewards/tasks',
  rewardTaskClaim: (id: number) => `/api/v1/rewards/tasks/${id}/claim`,
  rewardDrops: '/api/v1/rewards/drops',
  rewardDropClaim: (id: number) => `/api/v1/rewards/drops/${id}/claim`,
  rewardCards: '/api/v1/rewards/cards',
  rewardCard: (id: number) => `/api/v1/rewards/cards/${id}`,
  rewardBindingTokenReveal: '/api/v1/rewards/binding-token/reveal',

  // 管理面（管理面命名 = 营销，路径 /admin/marketing/*）
  adminRewardTasks: '/api/v1/admin/marketing/tasks',
  adminRewardTask: (id: number) => `/api/v1/admin/marketing/tasks/${id}`,
  adminRewardItems: '/api/v1/admin/marketing/items',
  adminRewardItem: (id: number) => `/api/v1/admin/marketing/items/${id}`,
  adminRewardGates: '/api/v1/admin/marketing/gates',
  adminRewardGate: (id: number) => `/api/v1/admin/marketing/gates/${id}`,
  adminRewardDrops: '/api/v1/admin/marketing/drops',
  adminRewardDrop: (id: number) => `/api/v1/admin/marketing/drops/${id}`,
  adminRewardConditionDrivers: '/api/v1/admin/marketing/condition-drivers',
  adminRewardModelOptions: '/api/v1/admin/marketing/model-options',
  adminRewardClaims: '/api/v1/admin/marketing/claims',
  adminRewardCards: '/api/v1/admin/marketing/cards',
} as const
