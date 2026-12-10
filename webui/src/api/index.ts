/**
 * STACK_V1 SD-01 + SD-02：REST SDK 的**唯一出口**（barrel）。
 *
 * 旧形态是「一个 1 400 行的文件 + 六 import 入口」：`adminApi` 单对象 121 方法横跨 16 个
 * 资源域，而门面又允许子路径直入 ⇒ 事实契约层散在子路径上，barrel 只是装饰品。现两刀合一：
 *  · 方法按资源域落 `api/resources/*.ts`（19 个模块，一域一文件）；
 *  · 消费面一律 `from '@/api'`（臂 `VS-26a` 禁子路径 import 回潮）。
 *
 * 刻意**不**在此导出两物：`http` 实例（拿到即可绕开 `normalizeError` 与布尔清洗裸发请求）
 * 与 `endpoints` 表（拿到即可自行拼 URL 绕过方法层）。设置键名与边界类型是契约而非路由，
 * 故 `endpoints/` 只放行 `SETTINGS_KEYS` 与两枚类型。
 *
 * 资源对象名与迁移前逐字一致；去冗余改名（如旧的 `createChannel`）已在拆分批次内
 * 完成，全仓零残留，漏改由 `vue-tsc` 直接判错。
 */
export * from './types'
export {
  accessToken,
  ApiError,
  apiErrorMessage,
  clearTokens,
  fieldErrors,
  hasPersistentRefresh,
  loadRefreshToken,
  normalizeError,
  oauthErrorMessage,
  storeTokens,
} from './http'
export * from './lib/snapshot'
export * from './sse'
export { SETTINGS_KEYS, type SettingBound, type SettingsNumericKey } from './endpoints'

export * from './resources/announcements'
export * from './resources/auth'
export * from './resources/gateway'
export * from './resources/payment'
export * from './resources/payment-admin'
export * from './resources/platform-account'
export * from './resources/provider-instances'
export * from './resources/keys'
export * from './resources/model-sync'
export * from './resources/catalog'
export * from './resources/routing'
export * from './resources/virtual-models'
export * from './resources/model-tags'
export * from './resources/users'
export * from './resources/batch'
export * from './resources/mail'
export * from './resources/maintenance'
export * from './resources/usage-admin'
// WO-164 令⑦:隐私政策/服务条款
export * from './resources/legal'
export * from './resources/settings'
export * from './resources/oauth-admin'
export * from './resources/ingress-lines'
export * from './resources/reserved-names'
export * from './resources/client-whitelist'
export * from './resources/model-vendor-rules'
export * from './resources/email-domain-rules'
export * from './resources/redeem-codes'
export * from './resources/invites'
// WO-162(令①③⑤):奖励中心用户面 + 管理面
export * from './resources/rewards'
