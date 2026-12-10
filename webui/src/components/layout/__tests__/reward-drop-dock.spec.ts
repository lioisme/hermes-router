import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { STORAGE_KEYS } from '@/lib/storage'

/**
 * 奖励投放 dock(WO-166 令①):
 *  - 卡面内层裁切与圆角同源(圆角溢出修复);
 *  - 手动关闭 = 写本机 dismissed 集合并隐藏 dock;
 *  - 关闭只影响 dock,奖励中心(/rewards)的投放数据不受影响(在页面 spec 钉)。
 */
const state = vi.hoisted(() => ({
  drops: [
    {
      id: 1,
      code: 'dr_ABC12345',
      title: 'Welcome drop',
      description: '',
      starts_at: null,
      ends_at: null,
      claimed: false,
      claimable: true,
      daily_limit: null,
      claimed_today: 0,
      daily_remaining: null,
      claim_period: 'daily',
      next_reset_at: new Date(Date.now() + 86_400_000).toISOString(),
      stock_ok: true,
      gates: [],
      rewards: [{ id: 1, code: 'rw_1', kind: 'quota_card', title: 'Starter', tokens: 1000, valid_days: 30, stock_total: null, stock_used: 0, stock_remaining: null, is_enabled: true, models: [], created_at: '', updated_at: '' }],
    },
  ],
  run: vi.fn(async () => {}),
}))

vi.mock('vue-router', () => ({
  useRoute: () => ({ path: '/usage' }),
}))

vi.mock('@/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/api')>()
  return {
    ...actual,
    rewardsApi: {
      drops: vi.fn(async () => state.drops),
      claimDrop: vi.fn(),
    },
  }
})

vi.mock('@/composables/useAsyncData', async () => {
  const { ref } = await import('vue')
  return {
    useAsyncData: () => ({ data: ref(state.drops), run: state.run }),
  }
})

vi.mock('@/lib/notify', () => ({
  notifyFromApiError: vi.fn(),
  notifySuccess: vi.fn(),
}))

import RewardDropDock from '@/components/layout/RewardDropDock.vue'

describe('RewardDropDock 手动关闭 (WO-166 令①)', () => {
  beforeEach(() => {
    localStorage.clear()
  })

  it('关闭后写入 dismissed 集合且 dock 隐藏', async () => {
    const w = mountInHost(RewardDropDock, { global: { stubs: { Transition: false } } })
    await flushPromises()
    expect(w.find('[data-testid="reward-drop-dock"]').exists()).toBe(true)

    await w.get('[data-testid="reward-drop-dismiss"]').trigger('click')
    await flushPromises()

    expect(w.find('[data-testid="reward-drop-dock"]').exists()).toBe(false)
    const stored = JSON.parse(localStorage.getItem(STORAGE_KEYS.dismissedDrops) ?? '{}')
    expect(stored.dr_ABC12345).toBeGreaterThan(Math.floor(Date.now() / 1000))
    w.unmount()
  })

  it('过期关闭记录(昨日)不再隐藏;业主令①只压当天', async () => {
    const past = Math.floor(Date.now() / 1000) - 60
    localStorage.setItem(STORAGE_KEYS.dismissedDrops, JSON.stringify({ dr_ABC12345: past }))
    const w = mountInHost(RewardDropDock, { global: { stubs: { Transition: false } } })
    await flushPromises()
    expect(w.find('[data-testid="reward-drop-dock"]').exists()).toBe(true)
    w.unmount()
  })

  it('关闭钮是整卡 Button 的兄弟(不在可点卡内嵌套)', async () => {
    const w = mountInHost(RewardDropDock, { global: { stubs: { Transition: false } } })
    await flushPromises()
    const card = w.get('[data-testid="reward-drop-card"]')
    expect(card.find('[data-testid="reward-drop-dismiss"]').exists()).toBe(false)
    w.unmount()
  })
})
