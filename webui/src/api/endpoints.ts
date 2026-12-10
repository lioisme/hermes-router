/**
 * 全部 REST 端点常量(唯一出处;webUI 仅与这些 HTTP API 通信)。
 * APEX_V1 D6(要求⑥):按域拆分 = endpoints/identity.ts(通用平台域)+
 * endpoints/gateway.ts(token 网关业务域);TANTALUM_V1 D8 增
 * endpoints/economy.ts(经济域:计划/订阅/钱包/兑换)。本文件为 barrel
 * 聚合出口(消费面 import 零改动),系统设置键 adminSettings 跨域共享置于此。
 * 域归属台账与禁引用面由 constitution_audit AX3/TA-07 静态断言守护。
 */
import { identityEndpoints } from './endpoints/identity'
import { economyEndpoints } from './endpoints/economy'
import { gatewayEndpoints } from './endpoints/gateway'
import { rewardsEndpoints } from './endpoints/rewards'

// HORIZON_V1 D5(REQ-03/NM-35):系统设置键名单源出口(键名 + 数值键集 + 域快照类型)
export {
  SETTINGS_KEYS,
  SETTINGS_NUMERIC_KEYS,
  type SettingBound,
  type SettingsKey,
  type SettingsNumericKey,
} from './endpoints/settings'

export const endpoints = {
  ...identityEndpoints,
  // 系统设置:单端点、键分域(通用键 ↔ account::settings / 业务键 ↔ db::settings)
  adminSettings: '/api/v1/admin/settings',
  // TANTALUM_V1 D8:经济域(门户计划/订阅/额度/钱包/兑换/计划治理)
  ...economyEndpoints,
  ...gatewayEndpoints,
  // WO-162:奖励域(任务/领取/额度卡;用户面 + 管理面)
  ...rewardsEndpoints,
} as const
