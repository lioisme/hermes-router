import { flushPromises } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'
import { mountInHost } from '@/tests/host'
import type {
  GiftCodeBatchDto,
  GiftDto,
  MarketingActivityAdminDto,
  MarketingTaskDto,
} from '@/api'

/**
 * Marketing admin (gifts / tasks / activities / gift codes):
 * four tabs, gift kind payloads, activity creation (multi-task + single gift
 * + popup), code batch creation and batch enable/disable/delete.
 */
const giftBalance: GiftDto = {
  id: 1,
  code: 'gift_balance',
  kind: 'balance',
  title: 'Ten dollars',
  description: '',
  amount_micros: 10_000_000,
  tokens: null,
  plan_code: null,
  valid_days: 30,
  is_enabled: true,
  models: [],
  created_at: '2026-12-01T00:00:00Z',
  updated_at: '2026-12-01T00:00:00Z',
}

const giftTokens: GiftDto = {
  id: 2,
  code: 'gift_tokens',
  kind: 'tokens',
  title: 'Token gift',
  description: '',
  amount_micros: null,
  tokens: 1000,
  plan_code: null,
  valid_days: 0,
  is_enabled: true,
  models: [{ id: 10, name: 'gpt-x' }],
  created_at: '2026-12-01T00:00:00Z',
  updated_at: '2026-12-01T00:00:00Z',
}

const taskOne: MarketingTaskDto = {
  id: 7,
  code: 'task_one',
  kind: 'github_star',
  params: { repo: 'acme/app' },
  title: 'First task',
  description: '',
  is_enabled: true,
  created_at: '',
  updated_at: '',
}

const taskTwo: MarketingTaskDto = {
  ...taskOne,
  id: 8,
  code: 'task_two',
  title: 'Second task',
}

const activity: MarketingActivityAdminDto = {
  id: 9,
  code: 'activity_welcome',
  title: 'Welcome activity',
  description: '',
  gift_id: 1,
  gift: giftBalance,
  task_ids: [7],
  starts_at: null,
  ends_at: null,
  daily_limit: 1,
  per_user_limit: 1,
  total_limit: null,
  popup: true,
  is_enabled: true,
  claimed_delivery: 3,
  created_at: '',
  updated_at: '',
}

const codeBatch: GiftCodeBatchDto = {
  id: 3,
  batch_uid: 'batch_spring',
  gift_id: 1,
  gift: giftBalance,
  title: 'Spring codes',
  memo: '',
  quantity: 10,
  redeemed: 2,
  expires_at: null,
  is_active: true,
  created_at: '',
}

vi.mock('@/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/api')>()
  return {
    ...actual,
    rewardsApi: {
      conditionDrivers: vi.fn(async () => [{ kind: 'github_star', label_key: 'marketing.driver.github_star', fields: [] }]),
      modelOptions: vi.fn(async () => [{ id: 10, name: 'gpt-x' }]),
      adminGifts: vi.fn(async () => ({ object: 'list', data: [giftBalance, giftTokens], total: 2, page: 1, page_size: 20 })),
      adminTasks: vi.fn(async () => ({ object: 'list', data: [taskOne, taskTwo], total: 2, page: 1, page_size: 20 })),
      adminActivities: vi.fn(async () => ({ object: 'list', data: [activity], total: 1, page: 1, page_size: 20 })),
      adminCodeBatches: vi.fn(async () => ({ object: 'list', data: [codeBatch], total: 1, page: 1, page_size: 20 })),
      createGift: vi.fn(async () => 1),
      updateGift: vi.fn(async () => undefined),
      deleteGift: vi.fn(async () => undefined),
      createTask: vi.fn(async () => 1),
      updateTask: vi.fn(async () => undefined),
      deleteTask: vi.fn(async () => undefined),
      createActivity: vi.fn(async () => 1),
      updateActivity: vi.fn(async () => undefined),
      deleteActivity: vi.fn(async () => undefined),
      createCodeBatch: vi.fn(async () => ({ id: 4, codes: ['CODE-AAAA', 'CODE-BBBB'] })),
      updateCodeBatch: vi.fn(async () => undefined),
      deleteCodeBatch: vi.fn(async () => undefined),
      codeItems: vi.fn(async () => ({
        object: 'list',
        data: [{ id: 11, code_hint: 'AAAA…', max_uses: 1, redeemed: 0, expires_at: null, is_active: true, created_at: '' }],
        total: 1,
        page: 1,
        page_size: 20,
      })),
      revealCode: vi.fn(async () => ({ code: 'CODE-PLAIN-AAAA', hint: 'AAAA…' })),
      codeClaims: vi.fn(async () => ({
        object: 'list',
        data: [{ id: 1, user_id: 'u-alice', gift_id: 1, redeemed_at: '2026-12-02T00:00:00Z' }],
        total: 1,
        page: 1,
        page_size: 20,
      })),
      batch: vi.fn(async () => ({ results: [{ id: '1', ok: true }], succeeded: 1, failed: 0 })),
    },
    clientWhitelistApi: { list: vi.fn(async () => []) },
    providerInstancesApi: { list: vi.fn(async () => ({ provider_instances: [] })) },
  }
})

vi.mock('@/stores/ui', () => ({ useUiStore: () => ({ listPageSize: 20 }) }))
vi.mock('@/stores/public-config', () => ({
  usePublicConfigStore: () => ({ oauthProviders: [], oauthProviderLabel: (id: string) => id }),
}))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => ({ ask: vi.fn(async () => true) }) }))
vi.mock('@/lib/notify', () => ({
  notifyBatchResult: vi.fn(),
  notifyErrorText: vi.fn(),
  notifyFromApiError: vi.fn(),
  notifySuccess: vi.fn(),
}))

import MarketingAdminPage from '@/pages/console/MarketingAdminPage.vue'
import { rewardsApi } from '@/api'

const router = createRouter({
  history: createMemoryHistory(),
  routes: [{ path: '/', component: { template: '<div />' } }],
})

type Mounted = Awaited<ReturnType<typeof mountPage>>

async function mountPage(tab = 'activities') {
  await router.push({ path: '/', query: { tab } })
  const w = mountInHost(MarketingAdminPage, { attachTo: document.body, global: { plugins: [router] } })
  await flushPromises()
  await flushPromises()
  return w
}

function plaintextWith(fragment: string): HTMLInputElement | undefined {
  return [...document.querySelectorAll<HTMLInputElement>('input[readonly]')]
    .find(el => el.value.includes(fragment))
}

function dialogEl(): HTMLElement | null {
  return document.querySelector<HTMLElement>('[role="dialog"]')
}

function setInput(el: HTMLElement | null, value: string) {
  expect(el, 'input').toBeTruthy()
  ;(el as HTMLInputElement).value = value
  el!.dispatchEvent(new Event('input', { bubbles: true }))
}

async function clickDialogButton(re: RegExp) {
  const dialog = dialogEl()
  const button = dialog
    ? [...dialog.querySelectorAll('button')].find(el => re.test(el.textContent ?? ''))
    : undefined
  expect(button, `dialog button ${re}`).toBeTruthy()
  button!.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  await flushPromises()
}

async function openRowMenu(w: Mounted, rowText: string) {
  const row = w.findAll('tbody tr').find(r => r.text().includes(rowText))
  expect(row, `row ${rowText}`).toBeTruthy()
  await row!.get('[data-testid="row-more"]').trigger('click')
  await flushPromises()
}

async function clickMenuItem(re: RegExp) {
  const items = [...document.body.querySelectorAll<HTMLElement>('[role="menuitem"], [data-slot="dropdown-menu-item"]')]
  const item = items.find(el => re.test(el.textContent ?? ''))
  expect(item, `menu item ${re}`).toBeTruthy()
  item!.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  await flushPromises()
}

afterEach(() => {
  vi.clearAllMocks()
})

describe('MarketingAdminPage four abstractions', () => {
  it('renders exactly four tabs and defaults to activities', async () => {
    const w = await mountPage()
    const tabs = w.findAll('[role="tab"]')
    expect(tabs).toHaveLength(4)
    expect(w.text()).toContain('Welcome activity')
    expect(w.text()).toContain('Ten dollars')
    for (const tab of tabs) {
      await tab.trigger('click')
      await flushPromises()
    }
    w.unmount()
  }, 60_000)

  it('creates a balance gift with micros and updates a token gift with model ids', async () => {
    const w = await mountPage('gifts')
    await w.get('[data-testid="marketing-gift-create"]').trigger('click')
    await flushPromises()
    setInput(document.querySelector('#gift-title'), 'Starter gift')
    await flushPromises()
    await clickDialogButton(/保存|Save/)

    expect(rewardsApi.createGift).toHaveBeenCalledWith(expect.objectContaining({
      kind: 'balance',
      title: 'Starter gift',
      amount_micros: 10_000_000,
      tokens: null,
      model_ids: [],
    }))

    await openRowMenu(w, 'Token gift')
    await clickMenuItem(/编辑|Edit/)
    await clickDialogButton(/保存|Save/)
    expect(rewardsApi.updateGift).toHaveBeenCalledWith(2, expect.objectContaining({
      kind: 'tokens',
      tokens: 1000,
      amount_micros: null,
      model_ids: [10],
    }))
    w.unmount()
  }, 60_000)

  it('creates an activity with one gift, multiple tasks and popup enabled', async () => {
    const w = await mountPage('activities')
    await w.get('[data-testid="marketing-activity-create"]').trigger('click')
    await flushPromises()
    setInput(document.querySelector('#activity-title'), 'Launch activity')

    // FilterSelect: pick gift 1.
    document.querySelector<HTMLElement>('[data-testid="activity-gift-select"]')!.click()
    await flushPromises()
    document.querySelector<HTMLElement>('[data-testid="activity-gift-select-option-1"]')!.click()
    await flushPromises()

    // MultiSelectCombobox: pick both tasks.
    const taskBox = [...document.querySelectorAll<HTMLElement>('button[role="combobox"]')]
      .find(el => el.getAttribute('aria-label') === 'Tasks')
    expect(taskBox, 'tasks combobox').toBeTruthy()
    taskBox!.click()
    await flushPromises()
    for (const label of ['First task', 'Second task']) {
      const option = [...document.querySelectorAll<HTMLElement>('[role="option"]')]
        .find(el => (el.textContent ?? '').includes(label))
      expect(option, `task option ${label}`).toBeTruthy()
      option!.click()
      await flushPromises()
    }
    document.querySelector<HTMLElement>('#activity-popup')!.click()
    await flushPromises()
    await clickDialogButton(/保存|Save/)

    expect(rewardsApi.createActivity).toHaveBeenCalledWith(expect.objectContaining({
      title: 'Launch activity',
      gift_id: 1,
      task_ids: [7, 8],
      popup: true,
    }))
    w.unmount()
  }, 60_000)

  it('creates a code batch, reveals a plaintext code and opens redemption records', async () => {
    const w = await mountPage('codes')
    await w.get('[data-testid="marketing-code-create"]').trigger('click')
    await flushPromises()
    expect(document.querySelector('#code-title')).toBeTruthy()
    await clickDialogButton(/保存|Save/)

    expect(rewardsApi.createCodeBatch).toHaveBeenCalledWith(expect.objectContaining({
      gift_id: 1,
      quantity: 10,
      expires_at: null,
    }))
    expect(plaintextWith('CODE-AAAA')).toBeDefined()
    document.querySelector<HTMLElement>('[data-testid="key-plaintext-close"]')!.click()
    await flushPromises()

    await openRowMenu(w, 'Spring codes')
    await clickMenuItem(/查看兑换码|View codes/)
    await flushPromises()
    expect(rewardsApi.codeItems).toHaveBeenCalledWith(3, 1, 20)
    document.querySelector<HTMLElement>('[data-testid="code-item-reveal-11"]')!.click()
    await flushPromises()
    expect(rewardsApi.revealCode).toHaveBeenCalledWith(11)
    expect(plaintextWith('CODE-PLAIN-AAAA')).toBeDefined()
    document.querySelector<HTMLElement>('[data-testid="key-plaintext-close"]')!.click()
    await flushPromises()
    document.querySelector<HTMLElement>('[data-testid="code-item-claims-11"]')!.click()
    await flushPromises()
    expect(rewardsApi.codeClaims).toHaveBeenCalledWith(11, 1, 20)
    expect(document.body.textContent).toContain('u-alice')
    w.unmount()
  }, 60_000)

  it('row switch and batch toolbar call partial-success batches', async () => {
    const w = await mountPage('gifts')
    await w.get('[data-testid="gift-enabled-1"]').trigger('click')
    await flushPromises()
    expect(rewardsApi.batch).toHaveBeenCalledWith('gifts', [1], 'disable')

    const rowCheckbox = w.findAll('tbody tr')[0]!.findAllComponents({ name: 'Checkbox' })[0]!
    await rowCheckbox.vm.$emit('update:model-value', true)
    await flushPromises()
    const toolbar = w.get('[data-slot="batch-toolbar"]')
    const buttons = toolbar.findAllComponents({ name: 'Button' })
    // BatchToolbar order: enable / disable / delete / clear.
    await buttons[2]!.trigger('click')
    await flushPromises()
    expect(rewardsApi.batch).toHaveBeenCalledWith('gifts', [1], 'delete')
    w.unmount()
  }, 60_000)
})
