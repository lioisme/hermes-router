import type { DriverTag, DriverType, ProviderDriver } from '@/api'
import { driverDescription, driverName } from '@/lib/domain/driverLabels'

export interface DriverFilter {
  q?: string
  type?: DriverType | 'all'
  tag?: DriverTag | 'all'
}

/** 驱动目录筛选（名称/描述/标识全文 + 类型 + 标签）。纯函数，前端对在册集过滤。 */
export function filterDrivers(drivers: readonly ProviderDriver[], filter: DriverFilter): ProviderDriver[] {
  const q = (filter.q ?? '').trim().toLowerCase()
  const type = filter.type ?? 'all'
  const tag = filter.tag ?? 'all'
  return drivers.filter((d) => {
    if (type !== 'all' && (d.driver_type ?? 'openapi') !== type) return false
    if (tag !== 'all' && !(d.tags ?? []).includes(tag as never)) return false
    if (!q) return true
    const haystack = `${driverName(d)} ${driverDescription(d)} ${d.name}`.toLowerCase()
    return haystack.includes(q)
  })
}
