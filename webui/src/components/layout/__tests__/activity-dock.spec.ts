import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { STORAGE_KEYS } from '@/lib/storage'

/**
 * Activity dock: only popup activities enter the dock; dismiss is stored per
 * activity code with a business-day expiry; the close button stays outside
 * the card button.
 */
const activity = {
  id: 1,
  code: 'activity_ABC12345',
  title: 'Welcome activity',
  description: '',
  gift: {
    id: 1,
    code: 'gift_1',
    kind: 'balance',
    title: 'Welcome gift',
    description: '',
    amount_micros: 10_000_000,
    tokens: null,
    plan_code: null,
    valid_days: 30,
    is_enabled: true,
    models: [],
    created_at: '',
    updated_at: '',
  },
  gift_models: null,
  starts_at: null,
  ends_at: null,
  popup: true,
  claimed: false,
  claimable: true,
  verification_required: false,
  daily_limit: null,
  claimed_today: 0,
  daily_remaining: null,
  per_user_limit: null,
  per_user_claimed: 0,
  per_user_remaining: null,
  total_limit: null,
  claimed_total: 0,
  total_remaining: null,
  claim_period: 'daily',
  next_reset_at: new Date(Date.now() + 86_400_000).toISOString(),
  tasks: [],
  progress: { known: true, current: 0, target: 0 },
}

const state = vi.hoisted(() => ({
  activities: [/* populated per test */] as typeof activity[],
  run: vi.fn(async () => {}),
}))

vi.mock('vue-router', () => ({
  useRoute: () => ({ path: '/usage' }),
  useRouter: () => ({ push: vi.fn() }),
}))

vi.mock('@/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/api')>()
  return {
    ...actual,
    rewardsApi: {
      activities: vi.fn(async () => state.activities),
      claimActivity: vi.fn(),
    },
  }
})

vi.mock('@/composables/useAsyncData', async () => {
  const { ref } = await import('vue')
  return {
    useAsyncData: () => ({ data: ref(state.activities), run: state.run }),
  }
})

vi.mock('@/lib/notify', () => ({
  notifyFromApiError: vi.fn(),
  notifySuccess: vi.fn(),
}))

import ActivityDock from '@/components/layout/ActivityDock.vue'

describe('ActivityDock popup-only and per-day dismiss', () => {
  beforeEach(() => {
    localStorage.clear()
    state.activities = [{ ...activity }]
  })

  it('dismiss writes a business-day record and hides the dock', async () => {
    const w = mountInHost(ActivityDock, { global: { stubs: { Transition: false } } })
    await flushPromises()
    expect(w.find('[data-testid="activity-dock"]').exists()).toBe(true)

    await w.get('[data-testid="activity-dock-dismiss"]').trigger('click')
    await flushPromises()

    expect(w.find('[data-testid="activity-dock"]').exists()).toBe(false)
    const stored = JSON.parse(localStorage.getItem(STORAGE_KEYS.dismissedActivities) ?? '{}')
    expect(stored.activity_ABC12345).toBeGreaterThan(Math.floor(Date.now() / 1000))
    w.unmount()
  })

  it('expired dismiss records no longer hide the dock', async () => {
    const past = Math.floor(Date.now() / 1000) - 60
    localStorage.setItem(STORAGE_KEYS.dismissedActivities, JSON.stringify({ activity_ABC12345: past }))
    const w = mountInHost(ActivityDock, { global: { stubs: { Transition: false } } })
    await flushPromises()
    expect(w.find('[data-testid="activity-dock"]').exists()).toBe(true)
    w.unmount()
  })

  it('only popup activities enter the dock', async () => {
    state.activities = [{ ...activity, popup: false }]
    const w = mountInHost(ActivityDock, { global: { stubs: { Transition: false } } })
    await flushPromises()
    expect(w.find('[data-testid="activity-dock"]').exists()).toBe(false)
    w.unmount()
  })

  it('the close button stays outside the activity card', async () => {
    const w = mountInHost(ActivityDock, { global: { stubs: { Transition: false } } })
    await flushPromises()
    const card = w.get('[data-testid="activity-card"]')
    expect(card.find('[data-testid="activity-dock-dismiss"]').exists()).toBe(false)
    w.unmount()
  })
})
