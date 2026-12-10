/**
 * STACK_V1 SD-01:`batchApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type { BatchOp, BatchResult } from '../types'

export const batchApi = {
  /** 批量管理(PORTAL_V2 §5.4;FERRUM_V1 D5 起 plans 随订阅域退役;SPECTRUM_V1 D4 增 redeem-codes) */
  async batch(resource: 'channels' | 'physical-models' | 'virtual-models' | 'users' | 'redeem-codes', ids: (number | string)[], op: BatchOp): Promise<BatchResult> {
    const pathMap = {
      channels: endpoints.adminChannelsBatch,
      'physical-models': endpoints.adminPhysicalModelsBatch,
      'virtual-models': endpoints.adminVirtualModelsBatch,
      users: endpoints.adminUsersBatch,
      'redeem-codes': endpoints.adminRedeemCodesBatch,
    } as const
    const { data } = await http.post<BatchResult>(pathMap[resource], { ids, op })
    return data
  },
}
