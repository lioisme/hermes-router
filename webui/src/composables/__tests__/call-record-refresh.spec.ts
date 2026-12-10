import { mount, flushPromises } from '@vue/test-utils'
import { effectScope } from 'vue'
import { focusManager, VueQueryPlugin } from '@tanstack/vue-query'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAsyncData } from '../useAsyncData'
import { queryClient } from '@/lib/query'

beforeEach(() => {
  vi.useFakeTimers()
  focusManager.setFocused(true)
})
afterEach(() => {
  queryClient.clear()
  focusManager.setFocused(undefined)
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('调用记录刷新由既有查询引擎承担', () => {
  it('等数量换请求及阶段结束仍刷新同一记录列表', async () => {
    let index = 0
    const states = [
      [{ id: 1, phase: 'requesting' }],
      [{ id: 2, phase: 'requesting' }],
      [{ id: 2, phase: null }],
    ]
    const fetcher = vi.fn(async () => ({ items: states[Math.min(index++, 2)]!, total: 1 }))
    let handle!: ReturnType<typeof useAsyncData<{ items: Array<{ id: number, phase: string | null }>, total: number }>>
    const wrapper = mount({
      setup() { handle = useAsyncData(fetcher, { arrayKey: 'items', refetchInterval: 1000 }); return () => null },
    }, { global: { plugins: [[VueQueryPlugin, { queryClient }]] } })
    await flushPromises()
    await vi.advanceTimersByTimeAsync(0)
    expect(handle.data.value?.items[0]?.id).toBe(1)
    await vi.advanceTimersByTimeAsync(1000)
    await flushPromises()
    expect(handle.data.value?.items[0]?.id).toBe(2)
    await vi.advanceTimersByTimeAsync(1000)
    await flushPromises()
    expect(handle.data.value?.items[0]?.phase).toBeNull()
    wrapper.unmount()
  })

  it('后台停止定时请求，作用域结束后不再刷新', async () => {
    const fetcher = vi.fn(async () => ({ items: [], total: 0 }))
    const scope = effectScope()
    scope.run(() => useAsyncData(fetcher, { arrayKey: 'items', refetchInterval: 1000 }))
    await flushPromises()
    await vi.advanceTimersByTimeAsync(0)
    const before = fetcher.mock.calls.length
    focusManager.setFocused(false)
    await vi.advanceTimersByTimeAsync(3000)
    expect(fetcher).toHaveBeenCalledTimes(before)
    focusManager.setFocused(true)
    await vi.advanceTimersByTimeAsync(1000)
    expect(fetcher.mock.calls.length).toBeGreaterThan(before)
    scope.stop()
    const stopped = fetcher.mock.calls.length
    await vi.advanceTimersByTimeAsync(3000)
    expect(fetcher).toHaveBeenCalledTimes(stopped)
  })
})
