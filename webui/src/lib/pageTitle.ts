import type { RouteLocationNormalizedGeneric, RouteMeta } from 'vue-router'
import type { MessageKey } from '@/locales'

/** 界面文本里出现即等于缺陷的形状(被强转的函数值被插值后必然命中)。 */
export const CODE_SHAPE_RE = /=>|\?\?\s*['"]|\bfunction\s*\(|\bString\(/

/**
 * CHROMA D6(不变量 V41)· 路由页题取键**单源解引用**。
 *
 * `meta.titleKey` 有两态:静态 `MessageKey`,或按 params 动态取键的**函数**
 * (设置分区 `/console/settings/:section`)。两态都存在的根因是页题键可能在
 * 记录装配期未知 —— 但**任何消费者一律经此式**,禁各自 `as MessageKey` 强转:
 * `t()` 的未知键回落是 `?? key`,函数作属性键被 `String()` 化后两查皆 miss,
 * 于是**函数对象本身**被当译文返回,`{{ }}` 插值打印出它的源码
 * (业主所见 Appbar `e=>zS(String(e.section??""))`,浏览器标题却正常 =
 * 只有 `applyTitle` 解了函数)。
 */
export function resolveTitleKey(route: {
  meta?: RouteMeta
  params?: RouteLocationNormalizedGeneric['params']
}): MessageKey | undefined {
  const raw = route.meta?.titleKey
  return typeof raw === 'function' ? raw(route.params ?? {}) : raw
}

/**
 * 路由参数取**文本**的单源(vue-router 的 params 值是 `string | string[]`,
 * 自建 meta 回调里更是 `unknown`)。直接把该形状插进模板/`String()` ⇒
 * 数组与对象会 stringify 成 `a,b` / `[object Object]`(typed lint 的
 * `no-base-to-string` / `restrict-template-expressions` 判据即为此立)。
 * 重复段(如 `?id=1&id=2`)取首值 = 与本仓路由形状的实际语义一致。
 */
export function routeParamText(value: unknown): string {
  if (typeof value === 'string') return value
  if (Array.isArray(value)) return typeof value[0] === 'string' ? value[0] : ''
  return ''
}
