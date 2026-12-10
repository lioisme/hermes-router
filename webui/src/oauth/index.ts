/**
 * OAuth 前端域模块(FORGE_V1 D8,业主要求 10;VANTAGE_V1 D7/D8/D9 补齐):
 * 目录页/管理页/回调页/待绑定快照/API 面集中于此,宿主页面仅经本公共面引用
 * —— OAuth 呈现层与业务页面解耦,域内文件可独立演进。
 *
 * REQ-04 落点(VANTAGE D7/D8 → CLARITY D6 修订):管理专属页 `/console/oauth` 仍在本域;
 * 用户侧绑定面自 `/connections` 专属页迁入 **`/user/:id` 的「第三方登录」段**
 * (`OAuthIdentitiesCard` 交互态)—— 两处并存即业主点名的功能冲突,故专属页退役、
 * 组件留在本域由资料页消费(VO-01「零独立界面」的清算方向不变)。
 *
 * RUTHERFORDIUM D2(RT-B1,令②):呈现件(按钮组/身份卡/图标/管理卡)入厂第四域
 * `components/oauth/`,消费唯一入口 = `@/lib/components`;本门面只留页面/组合式/API/快照。
 */
export { default as OAuthCallbackPage } from './pages/OAuthCallbackPage.vue'
export { default as OAuthAdminPage } from './pages/OAuthAdminPage.vue'
export { useOAuthIdentities } from './composables/useOAuthIdentities'
export { oauthApi, oauthAdminApi } from './api'
export type { OAuthDirectoryEntry, OAuthIdentityDto } from './api'
export {
  setPendingProvider,
  getPendingProvider,
  clearPendingProvider,
} from './pending'
