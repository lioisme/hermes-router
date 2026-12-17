import { flushPromises } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'
import { mountInHost } from '@/tests/host'
import type { GiftCodeBatchDto, GiftDto } from '@/api'

/**
 * Gift-code tab of the marketing admin: batch list, create dialog (gift /
 * quantity / validity), plaintext reveal, redemption records, enable/disable
 * and delete. Replaces the retired standalone redeem-codes page.
 */
const gift: GiftDto = {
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
  created_at: '',
  updated_at: '',
}

const batch: GiftCodeBatchDto = {
  id: 3,
  batch_uid: 'batch_spring',
  gift_id: 1,
  gift_ids: [1],
  gift,
  gifts: [gift],
  title: 'Spring codes',
  memo: 'campaign',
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
      conditionDrivers: vi.fn(async () => []),
      modelOptions: vi.fn(async () => []),
      adminGifts: vi.fn(async () => ({ object: 'list', data: [gift], total: 1, page: 1, page_size: 200 })),
      adminTasks: vi.fn(async () => ({ object: 'list', data: [], total: 0, page: 1, page_size: 200 })),
      adminActivities: vi.fn(async () => ({ object: 'list', data: [], total: 0, page: 1, page_size: 20 })),
      adminCodeBatches: vi.fn(async () => ({ object: 'list', data: [batch], total: 1, page: 1, page_size: 20 })),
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
        data: [{ id: 1, user_id: 'u-alice', username: 'alice', gift_id: 1, redeemed_at: '2026-12-02T00:00:00Z' }],
        total: 1,
        page: 1,
        page_size: 20,
      })),
      batch: vi.fn(async () => ({ results: [], succeeded: 1, failed: 0 })),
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

async function mountPage() {
  await router.push({ path: '/', query: { tab: 'codes' } })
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

async function clickDialogButton(re: RegExp) {
  const dialog = dialogEl()
  const button = dialog
    ? [...dialog.querySelectorAll('button')].find(el => re.test(el.textContent ?? ''))
    : undefined
  expect(button, `dialog button ${re}`).toBeTruthy()
  button!.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  await flushPromises()
}

async function openRowMenu(w: Mounted) {
  await w.get('[data-testid="row-more"]').trigger('click')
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

describe('Marketing gift-code tab', () => {
  it('renders the batch list with gift, quantity, redemptions and active state', async () => {
    const w = await mountPage()
    const text = w.text()
    expect(text).toContain('Spring codes')
    expect(text).toContain('Ten dollars')
    expect(text).toContain('10')
    expect(text).toContain('2')
    expect(w.find('[data-testid="code-enabled-3"]').exists()).toBe(true)
    w.unmount()
  }, 60_000)

  it('creates a batch with gift, quantity and validity, then shows plaintext once', async () => {
    const w = await mountPage()
    await w.get('[data-testid="marketing-code-create"]').trigger('click')
    await flushPromises()
    const quantity = document.querySelector<HTMLInputElement>('#code-quantity')!
    expect(quantity.value).toBe('10')
    await clickDialogButton(/保存|Save/)

    expect(rewardsApi.createCodeBatch).toHaveBeenCalledWith(expect.objectContaining({
      gift_ids: [1],
      quantity: 10,
      expires_at: null,
    }))
    const plain = plaintextWith('CODE-AAAA')
    expect(plain).toBeDefined()
    expect(plain!.value).toContain('CODE-BBBB')
    w.unmount()
  }, 60_000)

  it('reveals a code and opens redemption records from the batch detail', async () => {
    const w = await mountPage()
    await openRowMenu(w)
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
    expect(document.body.textContent).toContain('alice')
    w.unmount()
  }, 60_000)

  it('toggles active with the row switch and deletes through the row menu', async () => {
    const w = await mountPage()
    await w.get('[data-testid="code-enabled-3"]').trigger('click')
    await flushPromises()
    expect(rewardsApi.updateCodeBatch).toHaveBeenCalledWith(3, false)

    await openRowMenu(w)
    await clickMenuItem(/删除|Delete/)
    await flushPromises()
    expect(rewardsApi.deleteCodeBatch).toHaveBeenCalledWith(3)
    w.unmount()
  }, 60_000)

  it('batch toolbar disables and deletes selected batches', async () => {
    const w = await mountPage()
    const checkbox = w.findAll('tbody tr')[0]!.findAllComponents({ name: 'Checkbox' })[0]!
    await checkbox.vm.$emit('update:model-value', true)
    await flushPromises()
    const toolbar = w.get('[data-slot="batch-toolbar"]')
    const buttons = toolbar.findAllComponents({ name: 'Button' })
    await buttons[1]!.trigger('click')
    await flushPromises()
    expect(rewardsApi.updateCodeBatch).toHaveBeenCalledWith(3, false)

    await checkbox.vm.$emit('update:model-value', true)
    await flushPromises()
    await buttons[2]!.trigger('click')
    await flushPromises()
    expect(rewardsApi.deleteCodeBatch).toHaveBeenCalledWith(3)
    w.unmount()
  }, 60_000)
})
