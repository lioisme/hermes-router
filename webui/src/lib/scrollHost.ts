/**
 * 滚动宿主注册表(PLUMBUM_V1 D7 / 第七十一次业主令⑧ / 审计 PB-36)。
 *
 * 病灶(第一性原理):「纵向滚动宿主」是**跨壳不变量** —— 每个渲染腿恰有一个宿主
 * (登录态控制台 = 内容层 `#app-scroll`;匿名公网腿与门户/关于/图鉴等顶层页 =
 * **文档**)。旧实现把它写成**某一腿内的私有 id**:
 *
 *   `AppShell.vue` 里 `watch(route.path)(() => document.getElementById('app-scroll')
 *   .scrollTop = 0)`,而 `router/index.ts` 的 `scrollBehavior` 又 `return false`
 *   —— 框架兜底被主动放弃。于是:匿名腿 / 顶层公共页换页后**保留上一页滚动位置**
 *   (业主原话:A 页滑到底,进 B 页仍在底部)。
 *
 * 本模块 = 该不变量的**唯一所有者**:壳注册宿主,路由层在换页时统一复位**全部**
 * 已登记宿主(元素走 `scrollTop = 0`,文档走 `scrollTo(0, 0)`)。新增渲染腿只需
 * `registerScrollHost(...)`,不需要「记得在某处补一行 scrollTop」。
 *
 * 纪律:
 *  * 登记在 `onMounted`、注销在 `onUnmounted`(组件复用/热更新不留幽灵宿主);
 *  * 同页 query 变更**不复位**(既有语义,显式登记在路由层而非靠 `route.path` 隐式表达);
 *  * 纯函数 + 单一模块态,可被 vitest 直接驱动(无 router 依赖)。
 */

type ScrollHostResolver = () => HTMLElement | null

const hosts = new Map<string, ScrollHostResolver>()

/** 登记一枚滚动宿主(幂等:同 id 覆盖 resolver,支持组件重挂)。 */
export function registerScrollHost(id: string, resolve: ScrollHostResolver): void {
  hosts.set(id, resolve)
}

/** 注销(组件卸载时调用)。 */
export function unregisterScrollHost(id: string): void {
  hosts.delete(id)
}

/** 已登记宿主数量(测试与自检用)。 */
export function scrollHostCount(): number {
  return hosts.size
}

/**
 * 复位全部已登记宿主 **以及文档**(文档是匿名腿/顶层公共页的宿主,无条件复位:
 * 控制台腿下文档本就不滚动,复位是无副作用的幂等动作)。
 */
export function resetScrollHosts(): void {
  for (const resolve of hosts.values()) {
    const el = resolve()
    if (el) el.scrollTop = 0
  }
  // 文档宿主:vue-router 的 `scrollBehavior` 只覆盖它能感知的导航场景
  // (且旧实现 `return false` 主动放弃),这里补齐幂等兜底。
  if (typeof window !== 'undefined' && typeof window.scrollTo === 'function') {
    window.scrollTo(0, 0)
  }
}

/**
 * 换页是否应复位 —— **唯一判据**:路径变化即复位;同页 query/hash 变更不动
 * (筛选器/分页/Tab 沿用既有语义,用户预期留在原处)。
 */
export function shouldResetScroll(
  to: { path: string },
  from: { path: string },
): boolean {
  return to.path !== from.path
}

/** 测试/热重载用:清空注册表。 */
export function clearScrollHosts(): void {
  hosts.clear()
}
