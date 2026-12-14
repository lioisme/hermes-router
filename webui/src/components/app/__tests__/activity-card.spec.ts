import { describe, expect, it } from 'vitest'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'
import { formatNumber, formatUsd } from '@/lib/money'
import ActivityCard from '@/components/app/ActivityCard.vue'
import type { RewardActivityDto } from '@/api'

/**
 * T2(2026-12-15 令②):活动卡 = 普通卡片;任务要求常驻卡内;无「弹窗」徽标、
 * 无任务弹窗入口。
 */
function activityFixture(overrides: Partial<RewardActivityDto> = {}): RewardActivityDto {
  return {
    id: 1,
    code: 'activity_ABCD1234EFGH',
    title: 'Welcome activity',
    description: '',
    gift: {
      id: 1,
      code: 'gift_1',
      kind: 'balance',
      title: 'Welcome gift',
      description: '',
      amount_micros: 12_500_000,
      tokens: null,
      plan_code: null,
      valid_days: 30,
      is_enabled: true,
      models: [{ id: 10, name: 'gpt-x' }],
      created_at: '',
      updated_at: '',
    },
    gift_models: null,
    starts_at: null,
    ends_at: null,
    popup: true,
    claimed: false,
    claimable: false,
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
    claim_period: 'once',
    next_reset_at: '',
    tasks: [{
      id: 1,
      code: 'task_1',
      title: 'Star us',
      description: 'Star the repository',
      kind: 'github_star',
      params: { repo: 'acme/app' },
      progress: { known: true, current: 0, target: 1 },
      passed: false,
    }],
    progress: { known: true, current: 0, target: 1 },
    ...overrides,
  }
}

describe('ActivityCard standard card', () => {
  it('renders gift value, days, models, progress and inline task requirements', () => {
    const w = mountInHost(ActivityCard, { props: { activity: activityFixture() } })
    const text = w.text()
    expect(text).toContain('Welcome activity')
    expect(text).toContain('Welcome gift')
    expect(text).toContain(formatUsd(12.5))
    expect(text).toContain(t('rewards.rewardDays', { days: '30' }))
    expect(text).toContain('gpt-x')
    expect(text).toContain(t('rewards.taskProgress', { done: '0', total: '1' }))
    expect(text).toContain(t('rewards.tasksTitle'))
    expect(text).toContain(t('marketing.driver.github_star'))
    w.unmount()
  })

  it('has no popup badge and no task-dialog entry', () => {
    const w = mountInHost(ActivityCard, { props: { activity: activityFixture() } })
    const text = w.text()
    expect(text).not.toContain('弹窗')
    expect(w.find('[data-testid="activity-tasks-dialog"]').exists()).toBe(false)
    w.unmount()
  })

  it('unmet tasks show taskUnmet and keep the claim button disabled', () => {
    const w = mountInHost(ActivityCard, { props: { activity: activityFixture() } })
    const text = w.text()
    expect(text).toContain(t('rewards.taskUnmet'))
    expect(text).not.toContain(t('rewards.claimable'))
    const claim = w.get('[data-testid="activity-claim"]')
    expect(claim.attributes('disabled')).toBeDefined()
    w.unmount()
  })

  it('token gift renders the token amount and claimable state', () => {
    const w = mountInHost(ActivityCard, {
      props: {
        activity: activityFixture({
          claimable: true,
          popup: false,
          tasks: [{ ...activityFixture().tasks[0]!, passed: true, progress: { known: true, current: 1, target: 1 } }],
          progress: { known: true, current: 1, target: 1 },
          gift: { ...activityFixture().gift!, kind: 'tokens', title: 'Token gift', amount_micros: null, tokens: 2000, valid_days: 0 },
        }),
      },
    })
    const text = w.text()
    expect(text).toContain('Token gift')
    expect(text).toContain(formatNumber(2000))
    expect(text).toContain(t('rewards.claim'))
    expect(text).toContain(t('rewards.rewardNoExpiry'))
    w.unmount()
  })
})
