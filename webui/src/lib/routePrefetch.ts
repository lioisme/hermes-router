import type { RouteLocationRaw } from 'vue-router'

/**
 * 路由 chunk 预取(MOSCOVIUM_V1 D10;WO-114 令⑤)。
 *
 * 令⑤:「点击进入其它页面 = 先进入对应页面,而不是等加载出来后再进入」——
 * 页面为动态 import ⇒ URL 在 chunk 下载完成前不确认(守卫之后、组件解析之前)。
 * 本模块把「下载」从点击时刻前移到**意图时刻**(悬停/聚焦/按下)与**空闲时刻**
 * (首屏导航项 idle 预取),点击时 chunk 已在手 ⇒ 导航确认零网络等待。
 *
 * 纪律:只预取**页壳 chunk**(route.components 持有的动态 import 函数);
 * 幂等(cache 去重);失败静默(预取失败 = 点击时正常加载,零行为差)。
 * router.resolve 由路由装配侧注入([`configureRoutePrefetch`])—— 本模块零
 * 路由单例依赖(布局 spec 等纯挂载面不被牵连;未注入 = 整体 no-op)。
 */
const prefetched = new Set<string>()

type ResolveLike = (to: RouteLocationRaw) => {
  matched: Array<{ name?: string | symbol, path: string, components?: object | null }>
}

let resolveLike: ResolveLike | null = null

/** 路由装配侧注入(唯一调用点 = router/index.ts;测试注入 stub) */
export function configureRoutePrefetch(resolve: ResolveLike): void {
  resolveLike = resolve
}

/** 预取一个目的地(按 RouterLink 的 `to`;幂等;失败静默) */
export function prefetchTo(to: RouteLocationRaw): void {
  const resolve = resolveLike
  if (!resolve) return
  try {
    const resolved = resolve(to)
    const key = resolved.matched.map(r => String(r.name ?? r.path)).join('|')
    if (prefetched.has(key)) return
    prefetched.add(key)
    for (const record of resolved.matched) {
      for (const comp of Object.values(record.components ?? {})) {
        if (typeof comp === 'function') void (comp as () => Promise<unknown>)().catch(() => undefined)
      }
    }
  } catch {
    // 解析失败 = 静默;点击时正常加载
  }
}

/** 空闲预取(挂载后调用;首屏导航项集合) */
export function prefetchIdle(toList: RouteLocationRaw[]): void {
  const run = (): void => toList.forEach(t => prefetchTo(t))
  if ('requestIdleCallback' in window) {
    ;(window as Window & { requestIdleCallback: (cb: () => void, o?: { timeout: number }) => void })
      .requestIdleCallback(run, { timeout: 3000 })
  } else {
    setTimeout(run, 1500)
  }
}
