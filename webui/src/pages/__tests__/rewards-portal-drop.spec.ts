import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { STORAGE_KEYS } from '@/lib/storage'
import { t } from '@/locales'

/**
 * Activity center: activity cards / task progress / claim (balance + tokens) /
 * popup badge / claim history / quota cards / gift-code redemption.
 * Dock dismissal is local and must not hide the activity center.
 */
const giftBalance = {
  id: 1,
  code: 'gift_balance',
  kind: 'balance' as const,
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
}
const giftTokens = {
  ...giftBalance,
  id: 2,
  code: 'gift_tokens',
  kind: 'tokens' as const,
  title: 'Token gift',
  amount_micros: null,
  tokens: 2000,
  valid_days: 0,
  models: [{ id: 10, name: 'gpt-x' }],
}

const task = {
  id: 1,
  code: 'task_1',
  title: 'Star us',
  description: 'Star the repository',
  kind: 'github_star',
  params: { repo: 'acme/app' },
  progress: { known: true, current: 1, target: 1 },
  passed: true,
}

const activityBalance = {
  id: 1,
  code: 'activity_welcome',
  title: 'Welcome activity',
  description: '',
  gift: giftBalance,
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
  claim_period: 'once' as const,
  next_reset_at: '',
  tasks: [task],
  progress: { known: true, current: 1, target: 1 },
}

const activityTokens = {
  ...activityBalance,
  id: 2,
  code: 'activity_tokens',
  title: 'Token activity',
  gift: giftTokens,
}

const activityUntitled = {
  ...activityBalance,
  id: 3,
  code: 'activity_fallback',
  title: '',
  gift: { ...giftBalance, title: '' },
}

const card = {
  id: 5,
  card_uid: 'card_1',
  title: 'Starter card',
  tokens_total: 1000,
  tokens_used: 100,
  tokens_remaining: 900,
  valid_from: '2026-12-01T00:00:00Z',
  expires_at: null,
  status: 'active' as const,
  models: [{ id: 10, name: 'gpt-x' }],
}

vi.mock('@/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/api')>()
  return {
    ...actual,
    rewardsApi: {
      activities: vi.fn(async () => [activityBalance, activityTokens, activityUntitled]),
      cards: vi.fn(async () => ({ object: 'list', data: [card], total: 1, page: 1, page_size: 20 })),
      issues: vi.fn(async () => ({
        object: 'list',
        data: [{ id: 1, gift_id: 1, gift_title: 'Ten dollars', gift_code: 'gift-ten', source: 'activity', status: 'issued', issued_ref: 'ref', created_at: '2026-12-01T00:00:00Z', issued_at: '2026-12-01T00:00:00Z' }],
        total: 1,
        page: 1,
        page_size: 20,
      })),
      card: vi.fn(),
      claimActivity: vi.fn(async (id: number) => id === 1
        ? { claim: { claim_uid: 'c1', activity_id: 1, claimed_at: '' }, gift: giftBalance, cards: [], balance_micros: 10_000_000 }
        : { claim: { claim_uid: 'c2', activity_id: 2, claimed_at: '' }, gift: giftTokens, cards: [card], balance_micros: null }),
      redeemCode: vi.fn(async () => ({ gift: giftBalance, cards: [], balance_micros: 5_000_000 })),
    },
  }
})

vi.mock('@/stores/ui', () => ({ useUiStore: () => ({ listPageSize: 20 }) }))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => ({ ask: vi.fn(async () => true) }) }))
vi.mock('@/lib/notify', () => ({
  notifyErrorText: vi.fn(),
  notifyFromApiError: vi.fn(),
  notifySuccess: vi.fn(),
}))

import RewardsPortalPage from '@/pages/RewardsPortalPage.vue'
import { rewardsApi } from '@/api'

async function mountPage() {
  const w = mountInHost(RewardsPortalPage)
  await flushPromises()
  await flushPromises()
  return w
}

describe('Activity center (RewardsPortalPage)', () => {
  beforeEach(() => {
    localStorage.clear()
  })

  it('dock dismissal does not hide activities on the center page', async () => {
    localStorage.setItem(STORAGE_KEYS.dismissedActivities, JSON.stringify({ activity_welcome: 9999999999 }))
    const w = await mountPage()
    const cards = w.findAll('[data-testid="activity-card"]')
    expect(cards.length).toBeGreaterThan(0)
    expect(cards[0]!.text()).toContain('Welcome activity')
    w.unmount()
  })

  it('claims a balance activity and a token activity', async () => {
    const w = await mountPage()
    const claims = w.findAll('[data-testid="activity-claim"]')
    await claims[0]!.trigger('click')
    await flushPromises()
    expect(rewardsApi.claimActivity).toHaveBeenCalledWith(1)

    await claims[1]!.trigger('click')
    await flushPromises()
    expect(rewardsApi.claimActivity).toHaveBeenCalledWith(2)
    w.unmount()
  })

  it('renders standard cards with progress; the task list opens from a dialog', async () => {
    const w = await mountPage()
    const text = w.text()
    expect(text).not.toContain('弹窗')
    // 2026-12-15 令⑥:任务清单不再内联。
    expect(text).not.toContain(t('rewards.tasksTitle'))
    await w.get('[data-testid="activity-tasks-open"]').trigger('click')
    await vi.waitFor(() => {
      expect(document.body.textContent).toContain(t('rewards.tasksDialogTitle'))
    })
    expect(document.body.textContent).toContain(t('marketing.driver.github_star'))
    expect(text).toContain('Ten dollars')
    expect(text).toContain('Starter card')
    expect(rewardsApi.cards).toHaveBeenCalledWith(1, 20, expect.anything())
    expect(rewardsApi.issues).toHaveBeenCalledWith(1, 20, expect.anything())
    w.unmount()
  })

  it('activity without title falls back to its code', async () => {
    const w = await mountPage()
    expect(w.text()).toContain('activity_fallback')
    w.unmount()
  })

  it('no longer carries the redemption form (T4: moved back to the wallet)', async () => {
    const w = await mountPage()
    expect(w.find('[data-testid="rewards-redeem-input"]').exists()).toBe(false)
    expect(w.find('[data-testid="rewards-redeem-submit"]').exists()).toBe(false)
    expect(w.find('[data-testid="rewards-redeem-result"]').exists()).toBe(false)
    w.unmount()
  })
})
