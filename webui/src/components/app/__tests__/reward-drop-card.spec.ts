import { describe, expect, it } from 'vitest'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'
import { formatNumber } from '@/lib/money'
import RewardDropCard from '@/components/app/RewardDropCard.vue'
import type { RewardDropDto } from '@/api'

/**
 * 奖励投放卡圆角与 3D 翻转(TELLURIUM H5.5):
 * 半径单源;透视锚点在卡本体;inner 必须保留 preserve-3d 且不得带 overflow 裁切。
 */
const source = (async () => {
  const mods = import.meta.glob('../RewardDropCard.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(mods)[0] ?? ''
})()

describe('RewardDropCard 圆角单源', () => {
  it('半径派生变量存在且 face/徽标引用', async () => {
    const code = await source
    expect(code).toContain('--reward-card-radius: calc(var(--radius) * 1.6)')
    expect(code).toContain('border-radius: var(--reward-card-radius)')
    expect(code).toContain('.reward-card__badge { border-radius: 999px; }')
  })

  it('3D 翻转:卡本体透视 + inner preserve-3d 且无内层裁切', async () => {
    const code = await source
    expect(code).toMatch(/\.reward-card\s*\{[^}]*perspective: 1200px;/s)
    const inner = code.match(/\.reward-card__inner\s*\{[^}]*\}/s)?.[0] ?? ''
    expect(inner).toContain('transform-style: preserve-3d')
    // overflow 非 visible 会把 preserve-3d 强制降为 flat(翻转失真根因)。
    expect(inner).not.toContain('overflow: hidden')
    expect(code).toMatch(/\.reward-card__face\s*\{[^}]*overflow: hidden;/s)
    // glow 与 inner 是兄弟(Button 直子),不被 inner 裁掉
    const glowIdx = code.indexOf('class="reward-card__glow"')
    const innerIdx = code.indexOf('class="reward-card__inner"')
    expect(glowIdx).toBeGreaterThan(-1)
    expect(innerIdx).toBeGreaterThan(glowIdx)
  })
})

function dropFixture(overrides: Partial<RewardDropDto> = {}): RewardDropDto {
  return {
    id: 1,
    code: 'dp_ABCD1234EFGH',
    title: 'Multi reward',
    description: '',
    starts_at: null,
    ends_at: null,
    claimed: false,
    claimable: false,
    verification_required: false,
    daily_limit: null,
    claimed_today: 0,
    daily_remaining: null,
    total_limit: null,
    per_user_limit: null,
    claimed_total: 0,
    per_user_claimed: 0,
    total_remaining: null,
    per_user_remaining: null,
    claim_period: 'once',
    next_reset_at: '',
    stock_ok: true,
    gates: [{
      id: 1,
      code: 'gt_1',
      title: 'Token gate',
      description: 'Spend 1000 tokens',
      kind: 'token_usage',
      params: {},
      progress: { known: true, current: 10, target: 1000 },
      passed: false,
    }],
    rewards: [
      { id: 1, code: 'rw_1', kind: 'quota_card', title: 'Starter', tokens: 1000, valid_days: 30, stock_total: null, stock_used: 0, stock_remaining: null, is_enabled: true, models: [], created_at: '', updated_at: '' },
      { id: 2, code: 'rw_2', kind: 'quota_card', title: 'Booster', tokens: 2000, valid_days: 0, stock_total: 10, stock_used: 2, stock_remaining: 8, is_enabled: true, models: [], created_at: '', updated_at: '' },
    ],
    ...overrides,
  }
}

describe('RewardDropCard 多奖励 / 门槛 / 序列号 (v25)', () => {
  it('遍历全部奖励并展示各自 Token/有效期/库存,合计 Token', () => {
    const w = mountInHost(RewardDropCard, { props: { drop: dropFixture() } })
    const text = w.text()
    expect(text).toContain('Starter')
    expect(text).toContain('Booster')
    expect(text).toContain(formatNumber(1000))
    expect(text).toContain(formatNumber(2000))
    expect(text).toContain(formatNumber(3000))
    expect(text).toContain(t('rewards.rewardDays', { days: '30' }))
    expect(text).toContain(t('rewards.rewardNoExpiry'))
    expect(text).toContain(t('rewards.stockRemaining', { n: '8' }))
    w.unmount()
  })

  it('dp_ 前缀序列号正确去除', () => {
    const w = mountInHost(RewardDropCard, { props: { drop: dropFixture() } })
    expect(w.text()).toContain('1234EFGH')
    w.unmount()
  })

  it('未达成门槛时徽标显示未达成,绝不显示可领取', () => {
    const w = mountInHost(RewardDropCard, { props: { drop: dropFixture() } })
    const text = w.text()
    expect(text).toContain(t('rewards.gateUnmet'))
    expect(text).not.toContain(t('rewards.claimable'))
    expect(text).toContain(t('rewards.unmetGatesCount', { n: 1 }))
    expect(text).toContain('Spend 1000 tokens')
    w.unmount()
  })
})
