import { QueryClient } from '@tanstack/vue-query'

/**
 * STACK_V1 ST-01 / DEP-03:服务端状态引擎 = `@tanstack/vue-query`(唯一实例)。
 *
 * 单例而不是 `useQueryClient()` 注入:三处消费面都需要它 —— 组件内的门面
 * (`composables/useAsyncData`)、**store**(公共配置快照 `stores/public-config.ts`)
 * 与 **API 资源层**(写方法定义侧发射,如 `api/resources/plans-admin.ts`)。
 * 走注入的话后两者拿不到,
 * 只能再引一次插件 ⇒ 变成两份客户端(= 本仓最忌的第二状态源)。
 * `main.ts` 仍装 `VueQueryPlugin` 并传入同一实例,组件里直用官方组合式函数时不必带参数。
 *
 * 缺省值刻意保守,全部对齐改造前 `useAsyncData` 的实际行为:零重试、挂载即取、
 * 不做窗口聚焦重取。**要共享缓存的读点必须显式给 `queryKey`**(门面缺省给私有键),
 * 这样"接入库"与"改变行为"两件事被拆开,不会在一次迁移里悄悄改站点语义。
 */
export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      retry: false,
      staleTime: 0,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
  },
})

/** 唯一合法失效入口:写成功后调用(替代自研失效总线 = ST-04 / R-32 的退役路径) */
export function invalidateServerState(key?: readonly unknown[]): Promise<void> {
  return queryClient.invalidateQueries(key ? { queryKey: key } : undefined)
}

/**
 * 「服务端目录」域的键唯一映射(写侧与读侧同吃一处,禁两处各拼字符串)。
 * `invalidateServerState(catalogQueryKey(d))` 前缀匹配 ⇒ 该域全部读点一起失效。
 * 加域必须**同时**带读者(ST-03 的教训:只有写侧的域 = 空转失效面)。
 */
export const catalogQueryKey = (domain: 'plans' | 'vendors') => ['catalog', domain] as const

/** 公共配置快照的键(登录/注册页与管理台共用同一份缓存 = PS-03 的归一点) */
export const PUBLIC_CONFIG_QUERY_KEY = ['public-config'] as const
