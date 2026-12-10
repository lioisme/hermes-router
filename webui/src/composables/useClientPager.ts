import { computed, ref } from 'vue'
import { useUiStore } from '@/stores/ui'

/**
 * 客户端分页器(WO-123 令⑨):硬上限/低频管理面的表格统一接 PagerBar,
 * 全量数据在客户端切片 —— 零后端改动即满足「所有表格列表使用分页器」;
 * 无界增长面(调用记录/凭证等)走服务端 page/page_size,不用本器。
 * 住址 = composables 层(SI-10c:lib 为纯函数层,禁 Vue 运行时)。
 */
export function useClientPager<T>(source: () => T[]) {
  const ui = useUiStore()
  const page = ref(1)
  const pageSize = computed({
    get: () => ui.listPageSize,
    set: (v: number) => {
      ui.listPageSize = v
      page.value = 1
    },
  })
  const paged = computed(() => source().slice((page.value - 1) * pageSize.value, page.value * pageSize.value))
  const total = computed(() => source().length)
  return { page, pageSize, paged, total }
}
