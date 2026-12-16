import { computed } from 'vue'
import { providerInstancesApi } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { PROVIDER_DRIVERS_QUERY_KEY } from '@/lib/query'

/**
 * T9(2026-12-15 令⑨):提供商驱动目录单源。
 *
 * 七个消费面(新建/列表/配置/凭证/模型/两面板)共享同一 queryKey 与有限
 * staleTime —— 旧形态各自 `staleTime: Infinity` 时,服务端新增链接的驱动
 * 要硬刷新才出现;现在页面重进即按 60s 新鲜度重取。
 */
export function useProviderDrivers() {
  const handle = useAsyncData(
    () => providerInstancesApi.driverCatalog(),
    {
      arrayKey: 'drivers',
      queryKey: PROVIDER_DRIVERS_QUERY_KEY,
      staleTime: 60_000,
      gcTime: 300_000,
    },
  )
  return {
    handle,
    drivers: computed(() => handle.data.value?.drivers ?? []),
    unlinked: computed(() => handle.data.value?.unlinked_drivers ?? []),
  }
}
