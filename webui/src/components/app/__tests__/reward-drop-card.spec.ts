import { describe, expect, it } from 'vitest'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'
import { formatNumber, formatUsd } from '@/lib/money'
import ActivityCard from '@/components/app/ActivityCard.vue'
import type { RewardActivityDto } from '@/api'

/**
 * Activity card radius + 3D flip invariants (renamed from RewardDropCard).
 * Radius source of truth; perspective on the card; inner keeps preserve-3d.
 */
const source = (async () => {
  const mods = import.meta.glob('../ActivityCard.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(mods)[0] ?? ''
})()

describe('ActivityCard radius single source', () => {
  it('radius variable exists and face/badge reference it', async () => {
    const code = await source
    expect(code).toContain('--reward-card-radius: calc(var(--radius) * 1.6)')
    expect(code).toContain('border-radius: var(--reward-card-radius)')
    expect(code).toContain('.reward-card__badge { border-radius: 999px; }')
  })

  it('3D flip: perspective on card + preserve-3d inner without clipping', async () => {
    const code = await source
    expect(code).toMatch(/\.reward-card\s*\{[^}]*perspective: 1200px;/s)
    const inner = code.match(/\.reward-card__inner\s*\{[^}]*\}/s)?.[0] ?? ''
    expect(inner).toContain('transform-style: preserve-3d')
    expect(inner).not.toContain('overflow: hidden')
    expect(code).toMatch(/\.reward-card__face\s*\{[^}]*overflow: hidden;/s)
    const glowIdx = code.indexOf('class="reward-card__glow"')
    const innerIdx = code.indexOf('class="reward-card__inner"')
    expect(glowIdx).toBeGreaterThan(-1)
    expect(innerIdx).toBeGreaterThan(glowIdx)
  })
})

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

describe('ActivityCard gift / task / popup facts', () => {
  it('renders gift value, days, models, task progress and popup badge', () => {
    const w = mountInHost(ActivityCard, { props: { activity: activityFixture() } })
    const text = w.text()
    expect(text).toContain('Welcome activity')
    expect(text).toContain('Welcome gift')
    expect(text).toContain(formatUsd(12.5))
    expect(text).toContain(t('rewards.rewardDays', { days: '30' }))
    expect(text).toContain('gpt-x')
    expect(text).toContain(t('rewards.taskProgress', { done: '0', total: '1' }))
    expect(text).toContain(t('rewards.popupBadge'))
    w.unmount()
  })

  it('activity_ prefix serial keeps the last 8 characters', () => {
    const w = mountInHost(ActivityCard, { props: { activity: activityFixture() } })
    expect(w.text()).toContain('1234EFGH')
    w.unmount()
  })

  it('unmet tasks show taskUnmet, never claimable, and expose the task dialog entry', () => {
    const w = mountInHost(ActivityCard, { props: { activity: activityFixture() } })
    const text = w.text()
    expect(text).toContain(t('rewards.taskUnmet'))
    expect(text).not.toContain(t('rewards.claimable'))
    expect(text).toContain(t('rewards.viewTasks', { n: '1' }))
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
