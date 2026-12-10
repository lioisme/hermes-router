import type { ChartConfig } from '.'
import { isClient } from '@vueuse/core'
import { useId } from 'reka-ui'
import { h, render } from 'vue'

// Simple cache using a Map to store serialized object keys
const cache = new Map<string, string>()

// Convert object to a consistent string key
function serializeKey(key: Record<string, any>): string {
  return JSON.stringify(key, Object.keys(key).sort())
}

interface Constructor<P = any> {
  __isFragment?: never
  __isTeleport?: never
  __isSuspense?: never
  new (...args: any[]): {
    $props: P
  }
}

export function componentToString<P>(
  config: ChartConfig,
  component: Constructor<P>,
  props?: P,
  /** 额外缓存键签名(UI_V4 G-V1b):config/label 随外部状态(指标/语言)变化时,
   * 调用方经此纳入动态签名,避免命中旧渲染缓存。config 本体以同一引用传入并由调用方原位更新。 */
  cacheKey?: () => string,
  /** 载荷投影(WO-152 令④):非 XY 图(扇形)的 datum 形状与 `ChartTooltipContent`
   * 期望的「序列名→值」映射不同时,由调用方给出纯投影函数;缺省 = 原样。 */
  payloadOf?: (datum: any) => Record<string, any>,
) {
  if (!isClient)
    return

  // This function will be called once during mount lifecycle
  const id = useId()

  // https://unovis.dev/docs/auxiliary/Crosshair#component-props
  return (_data: any, x: number | Date) => {
    const raw = 'data' in _data ? _data.data : _data
    const data = payloadOf ? payloadOf(raw) : raw
    const serializedKey = `${id}-${cacheKey ? cacheKey() : ''}-${serializeKey(data)}`
    const cachedContent = cache.get(serializedKey)
    if (cachedContent)
      return cachedContent

    const vnode = h<unknown>(component, { ...props, payload: data, config, x })
    const div = document.createElement('div')
    render(vnode, div)
    cache.set(serializedKey, div.innerHTML)
    return div.innerHTML
  }
}
