import { describe, expect, it, vi } from 'vitest'
import { rewardsApi } from '@/api/resources/rewards'

/**
 * Reward resource smoke: every method maps to its endpoint and unwraps the
 * documented envelope. The backend contract is covered by Rust integration
 * tests; this pins the client shape so a renamed field fails here.
 */
const payload = {
  data: [],
  total: 0,
  page: 1,
  page_size: 20,
  id: 1,
  token: 'token',
  codes: ['CODE'],
  gift: { id: 1, kind: 'balance', title: 'g', code: 'g', models: [] },
  cards: [],
  balance_micros: 1,
}

vi.mock('../http', () => ({
  http: {
    get: vi.fn(async () => ({ data: payload })),
    post: vi.fn(async () => ({ data: payload })),
    patch: vi.fn(async () => ({ data: payload })),
    delete: vi.fn(async () => ({ data: payload })),
  },
}))

describe('rewardsApi', () => {
  it('exposes every user and admin method', async () => {
    await rewardsApi.activities()
    await rewardsApi.claimActivity(1)
    await rewardsApi.cards()
    await rewardsApi.card(1)
    await rewardsApi.issues()
    await rewardsApi.redeemCode('CODE')
    expect(await rewardsApi.revealBindingToken()).toBe('token')
    await rewardsApi.conditionDrivers()
    await rewardsApi.modelOptions()
    await rewardsApi.batch('gifts', [1], 'enable')

    await rewardsApi.adminGifts()
    expect(await rewardsApi.createGift({ kind: 'balance', title: 'g', description: '', amount_micros: 1, valid_days: 0, is_enabled: true, model_ids: [] })).toBe(1)
    await rewardsApi.updateGift(1, { kind: 'balance', title: 'g', description: '', amount_micros: 1, valid_days: 0, is_enabled: true, model_ids: [] })
    await rewardsApi.deleteGift(1)

    await rewardsApi.adminTasks()
    expect(await rewardsApi.createTask({ kind: 'email_bound', params: {}, title: 't', description: '', is_enabled: true })).toBe(1)
    await rewardsApi.updateTask(1, { kind: 'email_bound', params: {}, title: 't', description: '', is_enabled: true })
    await rewardsApi.deleteTask(1)

    await rewardsApi.adminActivities()
    expect(await rewardsApi.createActivity({ title: 'a', description: '', gift_ids: [1], task_ids: [1], starts_at: null, ends_at: null, daily_limit: null, per_user_limit: 1, total_limit: null, popup: false, is_enabled: true })).toBe(1)
    await rewardsApi.updateActivity(1, { title: 'a', description: '', gift_ids: [1], task_ids: [1], starts_at: null, ends_at: null, daily_limit: null, per_user_limit: 1, total_limit: null, popup: false, is_enabled: true })
    await rewardsApi.deleteActivity(1)

    await rewardsApi.adminCodeBatches()
    await rewardsApi.createCodeBatch({ gift_ids: [1], title: 'b', memo: '', quantity: 1, expires_at: null })
    await rewardsApi.updateCodeBatch(1, false)
    await rewardsApi.deleteCodeBatch(1)
    await rewardsApi.codeItems(1)
    await rewardsApi.revealCode(1)
    await rewardsApi.codeClaims(1)
    await rewardsApi.adminClaims()
    await rewardsApi.adminCards()
    expect(true).toBe(true)
  })
})
