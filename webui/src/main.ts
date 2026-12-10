import { notifyError, notifyWarn } from '@/lib/notify'
import { reportUnhandled, setDiagnosticsRouteReader } from '@/lib/diagnostics'
import { bootLocale, i18n } from './locales'
import { VueQueryPlugin } from '@tanstack/vue-query'
import { createPinia } from 'pinia'
import { queryClient } from './lib/query'
import { createApp } from 'vue'
import App from './App.vue'
import { onUnauthorized } from './api/http'
import router from './router'
import { installGuards } from './router'
import { useSessionStore } from './stores/session'
import { usePublicConfigStore } from './stores/public-config'
// CAESIUM_V1 D1(业主要求①):第三方基元的**样式入口是资产**(不变量 V54)—— vue-sonner 的 JS
// 产物零样式注入,`./style.css` 不手工 import 就没有 `.sonner-toaster{position:fixed}`,
// 吐司于是以普通块级列表落进文档流(业主所见「以文本方式挤占界面」)。
// 序:先于本站 index.css,令 token 覆写仍能从上层生效。
import 'vue-sonner/style.css'
import './assets/index.css'

const app = createApp(App)
const pinia = createPinia()

app.use(pinia)
// STACK_V1 ST-01:服务端状态引擎(单例见 lib/query.ts;门面显式传同一实例,store 也吃它)
app.use(VueQueryPlugin, { queryClient })
// STACK_V1 IC-02:i18n 引擎 = vue-i18n(官方插件安装;业务面经 `locales::t` 单出口取词)
app.use(i18n)

// 守卫依赖 Pinia store，必须在安装 Pinia 之后注册
installGuards(router)
app.use(router)

// MOSCOVIUM_V1 D10(令⑤):会话/公共配置**启动期并行单飞** —— 守卫 await 的
// 是这里已在途的同一 promise(probeOnce 单飞),逐跳零新网络等待;冷启动骨架
// 由 App.vue 的 boot 浮层承载。旧形把首跳押在守卫内首次发起的往返之后。
void useSessionStore().ensureReady()
void usePublicConfigStore().ensurePublicConfigFresh()

/**
 * OBSIDIAN_V1 D9(业主要求⑭「无论成功还是失败都必须有提示」的**结构性**收口)
 * + STACK_V1 QG-04(错误可归因:现场入有界诊断环,与 `x-request-id` 同处)。
 *
 * 此前反复整改仍漏的第一根因:失败反馈靠每个调用点自觉 `catch + toast`,
 * 漏一个即静默;而门禁枚举的是「页面文件 + 正则」,不是「操作」⇒ 无 catch 的
 * 路径(如复制 ID)压根不在任何集合里。
 *
 * 本段把「漏 catch」变成不可能:任何未被 catch 的异常 / rejection 一律出吐司。
 * 已自行处理失败的调用点不受影响(rejection 已被处理 ⇒ 事件不触发),
 * 因此无双吐司风险。
 *
 * 腿的分工(三条都留现场,**上报**按 §7「零遥测」条刻意不做):
 *  · vue      = 组件树内未捕获异常(`app.config.errorHandler`);
 *  · rejection = 未处理的 promise(含漏 `await`/漏 catch);
 *  · window   = 组件树外的同步脚本错误。其中 `error === null` 的形态是**资源加载失败**
 *    (图标/分块 404),只留现场不吐司 —— 给用户弹「未知错误」是假反馈。
 */
setDiagnosticsRouteReader(() => router.currentRoute.value?.fullPath ?? window.location.pathname)

app.config.errorHandler = (err, _instance, info) => {
  // OSMIUM_V1 D1(V64):现场照记,吐司按签名去重后的「首次」才发 ——
  // 风暴期一次抖动可连发数十条同签名错误,逐条建吐司本身就是掉帧与「闪退」的放大器。
  if (reportUnhandled(err, 'vue', info)) notifyError(err)
}

window.addEventListener('unhandledrejection', (event) => {
  if (reportUnhandled(event.reason, 'rejection')) notifyError(event.reason)
})

window.addEventListener('error', (event) => {
  const cause = event.error ?? event.message
  if (reportUnhandled(cause, 'window') && event.error) notifyError(cause)
})

// 401 刷新失败（会话彻底失效）→ 清会话并回登录页（携带 next）。
// RECTIFY_V2 D5-⑧:不再静默,toast 告知会话过期（auth.sessionExpired）
onUnauthorized(() => {
  const session = useSessionStore()
  session.reset()
  const current = router.currentRoute.value
  if (current.path !== '/login') {
    notifyWarn('auth.sessionExpired')
    void router.push({ path: '/login', query: { next: current.fullPath } })
  }
})

// 会话恢复唯一入口：路由守卫的 ensureReady 单飞（HARDEN_V1 T4.2）。
// 首次导航（含整页刷新直链）必经 beforeEach → probe 恰好执行一次，
// 不再另行直调 probe，消除启动双并发请求。

/**
 * OBSIDIAN_V2 要求⑥(业主要求原话:「刷新页面会闪出初始名称」):
 * 首帧品牌读 `hermes-router:brand` 缓存(`stores/brand.ts` 装载即读),**不等网络**。
 *
 * CAESIUM_V1 D8(业主要求⑧ · 不变量 V50):旧形态把 `mount()` 押在公共配置网络往返之后
 * (最 1500ms 竞速)⇒ 每次刷新先空一帧白屏,
 * 正是「刷新闪烁」的第一因。缓存已足以保证「不闪厂牌名」(无缓存 = 品牌段缺位,
 * V22 零兜底纪律),故挂载一律立即;配置的迟到由 computed 自愈。
 * 后台再拉一次以刷新开关位(注册/邮箱/校验策略)。
 *
 * STACK_V1 IC-03 的唯一例外:**词典装载先于挂载**。这不是把 D8 撤掉的闸装回来 ——
 * D8 撤的是「押在 API 往返上」的挂载闸(未缓存时每次刷新都可能白 1.5s);这里等的是
 * **同源静态 chunk**,且在 `locales/index.ts` 模块求值期就已发出(与本行以下的解析并行),
 * 缺省语种 zh 恒静态在场 ⇒ 中文访问零等待。等不到的形状只有一种:装载失败 ⇒
 * 照常挂载(走 IC-04 回退链)并把拒绝留进诊断环 —— 「白屏等一个坏 chunk」比
 * 「语言回落但可用」更糟。
 */
function mountApp(): void {
  app.mount('#app')
  usePublicConfigStore().ensurePublicConfigFresh()
}

bootLocale().then(mountApp, (err: unknown) => {
  reportUnhandled(err, 'window')
  mountApp()
})
