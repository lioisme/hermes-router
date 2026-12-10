import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { STORAGE_KEYS } from '@/lib/storage'

/**
 * dock 的「手动关闭」只记在本机 dismissed 集合;奖励中心 `/rewards` 仍按服务端
 * 投放数据正常展示与领取(组件级回归)。
 */
const drop = {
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
  stock_ok: true,
  gates: [],
  rewards: [{ id: 1, code: 'rw_1', kind: 'quota_card', title: 'Starter', tokens: 1000, valid_days: 30, stock_total: null, stock_used: 0, stock_remaining: null, is_enabled: true, models: [], created_at: '', updated_at: '' }],
}

const task = {
  id: 9,
  code: 'task_alpha',
  title: '',
  description: '',
  starts_at: null,
  ends_at: null,
  claimed: false,
  claimable: true,
  daily_limit: null,
  claimed_today: 0,
  daily_remaining: null,
  stock_ok: true,
  gates: [{ id: 3, code: 'g1', title: 'Legacy gate', kind: 'token_usage', params: {}, progress: { known: true, current: 0, target: 1 }, passed: false }],
  progress: { known: true, current: 0, target: 1 },
  rewards: [],
}

vi.mock('@/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/api')>()
  return {
    ...actual,
    rewardsApi: {
      tasks: vi.fn(async () => [task]),
      drops: vi.fn(async () => [drop]),
      cards: vi.fn(async () => ({ data: [], total: 0 })),
      card: vi.fn(),
      claim: vi.fn(),
      claimDrop: vi.fn(),
      revealBindingToken: vi.fn(),
    },
  }
})

vi.mock('@/stores/ui', () => ({ useUiStore: () => ({ listPageSize: 20 }) }))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => ({ ask: vi.fn(async () => true) }) }))
vi.mock('@/lib/notify', () => ({
  notifyFromApiError: vi.fn(),
  notifySuccess: vi.fn(),
}))

vi.mock('@/composables/useAsyncData', async () => {
  const { ref, computed } = await import('vue')
  let n = 0
  return {
    useAsyncData: () => {
      const idx = n++ % 3
      const data = idx === 0 ? [task] : idx === 1 ? [drop] : { data: [], total: 0 }
      return {
        data: ref(data),
        loading: ref(false),
        error: ref(null),
        loadedOnce: ref(true),
        phase: computed(() => 'ready' as const),
        listLength: computed(() => Array.isArray(data) ? data.length : 0),
        run: vi.fn(async () => {}),
        patchItem: vi.fn(() => true),
        applySnapshot: vi.fn(async () => {}),
        removeItem: vi.fn(() => true),
      }
    },
  }
})

import RewardsPortalPage from '@/pages/RewardsPortalPage.vue'

describe('奖励中心不受 dock 关闭影响 (WO-166 令①)', () => {
  beforeEach(() => {
    localStorage.setItem(STORAGE_KEYS.dismissedDrops, JSON.stringify([drop.code]))
  })

  it('dismissed 集合中有该 code,奖励中心仍渲染投放卡', async () => {
    const w = mountInHost(RewardsPortalPage, { global: { stubs: { Transition: false } } })
    await flushPromises()
    const cards = w.findAll('[data-testid="reward-drop-card"]')
    expect(cards.length).toBeGreaterThan(0)
    expect(cards[0]!.text()).toContain('Welcome drop')
    w.unmount()
  })

  it('任务无标题时回落到 task.code,不再借用 gates[0].title', async () => {
    const w = mountInHost(RewardsPortalPage, { global: { stubs: { Transition: false } } })
    await flushPromises()
    const text = w.text()
    expect(text).toContain('task_alpha')
    expect(text).not.toContain('Legacy gate')
    w.unmount()
  })
})
