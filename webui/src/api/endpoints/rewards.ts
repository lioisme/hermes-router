/**
 * Promotion domain endpoints (2026-12-13): gifts, tasks, activities and gift
 * codes under one marketing surface (user + admin).
 */
export const rewardsEndpoints = {
  // User surface (JWT only)
  rewardActivities: '/api/v1/rewards/activities',
  rewardActivityClaim: (id: number) => `/api/v1/rewards/activities/${id}/claim`,
  rewardCards: '/api/v1/rewards/cards',
  rewardCard: (id: number) => `/api/v1/rewards/cards/${id}`,
  rewardIssues: '/api/v1/rewards/issues',
  rewardCodeRedeem: '/api/v1/rewards/codes/redeem',
  rewardBindingTokenReveal: '/api/v1/rewards/binding-token/reveal',

  // Admin surface (paths /admin/marketing/*)
  adminMarketingGifts: '/api/v1/admin/marketing/gifts',
  adminMarketingGift: (id: number) => `/api/v1/admin/marketing/gifts/${id}`,
  adminMarketingGiftsBatch: '/api/v1/admin/marketing/gifts/batch',
  adminMarketingTasks: '/api/v1/admin/marketing/tasks',
  adminMarketingTask: (id: number) => `/api/v1/admin/marketing/tasks/${id}`,
  adminMarketingTasksBatch: '/api/v1/admin/marketing/tasks/batch',
  adminMarketingActivities: '/api/v1/admin/marketing/activities',
  adminMarketingActivity: (id: number) => `/api/v1/admin/marketing/activities/${id}`,
  adminMarketingActivitiesBatch: '/api/v1/admin/marketing/activities/batch',
  adminMarketingCodes: '/api/v1/admin/marketing/codes',
  adminMarketingCode: (id: number) => `/api/v1/admin/marketing/codes/${id}`,
  adminMarketingCodeItems: (id: number) => `/api/v1/admin/marketing/codes/${id}/items`,
  adminMarketingCodeItemReveal: (id: number) => `/api/v1/admin/marketing/code-items/${id}/reveal`,
  adminMarketingCodeItemClaims: (id: number) => `/api/v1/admin/marketing/code-items/${id}/claims`,
  adminMarketingConditionDrivers: '/api/v1/admin/marketing/condition-drivers',
  adminMarketingModelOptions: '/api/v1/admin/marketing/model-options',
  adminMarketingClaims: '/api/v1/admin/marketing/claims',
  adminMarketingCards: '/api/v1/admin/marketing/cards',
} as const
