import { flushPromises } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'
import { mountInHost } from '@/tests/host'
import { formatNumber } from '@/lib/money'
import type { RewardDropAdminDto, RewardTaskAdminDto } from '@/api'

/**
 * 营销管理页 v25:任务/投放行内启停 + 内嵌门槛/奖励展示 + 限额列。
 * rewardsApi 全 mock,零真实网络。
 */
const gate = {
  id: 1,
  code: 'gt_1',
  title: 'Star gate',
  description: 'Star the repository to unlock',
  kind: 'github_star',
  params: { repo: 'acme/app' },
  is_enabled: true,
  created_at: '',
  updated_at: '',
}

const item = {
  id: 1,
  code: 'rw_1',
  kind: 'quota_card' as const,
  title: 'Starter',
  tokens: 1000,
  valid_days: 30,
  stock_total: null,
  stock_used: 0,
  stock_remaining: null,
  is_enabled: true,
  models: [],
  created_at: '',
  updated_at: '',
}

const task: RewardTaskAdminDto = {
  id: 1,
  code: 'tk_1',
  gate_ids: [1],
  gates: [gate],
  title: 'First task',
  description: '',
  starts_at: null,
  ends_at: null,
  daily_limit: 1,
  total_limit: 100,
  per_user_limit: 1,
  claimed_total: 3,
  is_enabled: true,
  item_ids: [1],
  items: [item],
  created_at: '',
  updated_at: '',
}

const drop: RewardDropAdminDto = {
  id: 2,
  code: 'dp_1',
  title: '',
  description: '',
  starts_at: null,
  ends_at: null,
  daily_limit: null,
  total_limit: null,
  per_user_limit: null,
  claimed_total: 0,
  is_enabled: false,
  item_ids: [1],
  gate_ids: [1],
  items: [item],
  gates: [gate],
  created_at: '',
  updated_at: '',
}

vi.mock('@/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/api')>()
  return {
    ...actual,
    rewardsApi: {
      conditionDrivers: vi.fn(async () => []),
      adminItems: vi.fn(async () => ({ data: [item], total: 1, page: 1, page_size: 200 })),
      adminGates: vi.fn(async () => ({ data: [gate], total: 1, page: 1, page_size: 200 })),
      adminTasks: vi.fn(async () => ({ data: [task], total: 1, page: 1, page_size: 20 })),
      adminDrops: vi.fn(async () => ({ data: [drop], total: 1, page: 1, page_size: 20 })),
      adminClaims: vi.fn(async () => ({ data: [], total: 0, page: 1, page_size: 20 })),
      adminCards: vi.fn(async () => ({ data: [], total: 0, page: 1, page_size: 20 })),
      modelOptions: vi.fn(async () => []),
      batch: vi.fn(async () => ({ items: [], affected: 1 })),
      createTask: vi.fn(async () => ({})),
      updateTask: vi.fn(async () => ({})),
      deleteTask: vi.fn(async () => ({})),
      createItem: vi.fn(async () => ({})),
      updateItem: vi.fn(async () => ({})),
      deleteItem: vi.fn(async () => ({})),
      createGate: vi.fn(async () => ({})),
      updateGate: vi.fn(async () => ({})),
      deleteGate: vi.fn(async () => ({})),
      createDrop: vi.fn(async () => ({})),
      updateDrop: vi.fn(async () => ({})),
      deleteDrop: vi.fn(async () => ({})),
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

async function mountPage(view = 'tasks') {
  await router.push({ path: '/', query: { view } })
  const w = mountInHost(MarketingAdminPage, { global: { plugins: [router] } })
  await flushPromises()
  await flushPromises()
  return w
}

type Mounted = Awaited<ReturnType<typeof mountPage>>

function dialogEl(): HTMLElement | null {
  return document.querySelector<HTMLElement>('[role="dialog"]')
}

async function clickCreateButton(w: Mounted) {
  const button = w.findAll('button')
    .find(el => /新建|新增|创建|New|Create/i.test(el.text()))
  expect(button, 'create button').toBeTruthy()
  await button!.trigger('click')
  await flushPromises()
}

async function clickDialogSave() {
  const dialog = dialogEl()
  const button = dialog
    ? [...dialog.querySelectorAll('button')].find(el => /保存|Save/i.test(el.textContent ?? ''))
    : undefined
  expect(button, 'save button').toBeTruthy()
  button!.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  await flushPromises()
}

function clickDialogCancel() {
  const dialog = dialogEl()
  const button = dialog
    ? [...dialog.querySelectorAll('button')].find(el => /取消|Cancel/i.test(el.textContent ?? ''))
    : undefined
  button?.dispatchEvent(new MouseEvent('click', { bubbles: true }))
}

async function openRowMenu(w: Mounted) {
  const more = w.findAll('button[aria-label]')
    .find(el => /更多|More|操作|Actions/i.test(el.attributes('aria-label') ?? ''))
  expect(more, 'row menu').toBeTruthy()
  await more!.trigger('click')
  await flushPromises()
}

async function clickMenuItem(re: RegExp) {
  const items = [...document.body.querySelectorAll<HTMLElement>('[role="menuitem"], [data-slot="dropdown-menu-item"]')]
  const item = items.find(el => re.test(el.textContent ?? ''))
  expect(item, `menu item ${re}`).toBeTruthy()
  item!.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  await flushPromises()
}

describe('MarketingAdminPage v25 行内启停与内嵌事实', () => {
  it('任务行显示 title/code、门槛说明与全部奖励', async () => {
    const w = await mountPage()
    const text = w.text()
    expect(text).toContain('First task')
    expect(text).toContain('tk_1')
    expect(text).toContain('Star gate')
    expect(text).toContain('Star the repository to unlock')
    expect(text).toContain('Starter')
    expect(text).toContain(formatNumber(1000))
    expect(text).toContain('100')
    expect(text).toContain('3')
    w.unmount()
  }, 60_000)

  it('行内 StatusSwitchCell 调 batch(tasks,[id],disable) 并刷新列表', async () => {
    const w = await mountPage()
    const toggle = w.find('[data-testid="task-enabled-1"]')
    expect(toggle.exists()).toBe(true)
    await toggle.trigger('click')
    await flushPromises()
    expect(rewardsApi.batch).toHaveBeenCalledWith('tasks', [1], 'disable')
    expect(vi.mocked(rewardsApi.adminTasks)).toHaveBeenCalledTimes(2)
    w.unmount()
  }, 60_000)

  it('六 tab 全部渲染(空态与有数据态)', async () => {
    const w = await mountPage()
    const tabs = w.findAll('[role="tab"]')
    expect(tabs.length).toBe(6)
    for (const tab of tabs) {
      await tab.trigger('click')
      await flushPromises()
    }
    w.unmount()
  }, 60_000)

  it('创建奖励/投放并校验任务/门槛必填', async () => {
    // items: 标题必填 → 填写后保存
    let w = await mountPage('items')
    await clickCreateButton(w)
    const itemTitle = document.querySelector<HTMLInputElement>('#item-title')
    expect(itemTitle).toBeTruthy()
    itemTitle!.value = 'Starter'
    itemTitle!.dispatchEvent(new Event('input', { bubbles: true }))
    await flushPromises()
    await clickDialogSave()
    expect(vi.mocked(rewardsApi.createItem)).toHaveBeenCalled()
    w.unmount()

    // drops: 无必填字段 → 直接保存
    w = await mountPage('drops')
    await clickCreateButton(w)
    expect(document.querySelector('#drop-title')).toBeTruthy()
    await clickDialogSave()
    expect(vi.mocked(rewardsApi.createDrop)).toHaveBeenCalled()
    w.unmount()

    // tasks: gate 必填 → 保存被拦截
    w = await mountPage('tasks')
    await clickCreateButton(w)
    await clickDialogSave()
    expect(vi.mocked(rewardsApi.createTask)).not.toHaveBeenCalled()
    expect(document.querySelector('[data-testid="task-save-error"]')).toBeTruthy()
    clickDialogCancel()
    w.unmount()

    // gates: 缺 condition → 保存被拦截
    w = await mountPage('gates')
    await clickCreateButton(w)
    await clickDialogSave()
    expect(vi.mocked(rewardsApi.createGate)).not.toHaveBeenCalled()
    expect(document.querySelector('[data-testid="gate-save-error"]')).toBeTruthy()
    clickDialogCancel()
    w.unmount()
  }, 60_000)

  it('行菜单打开编辑与明细,删除走确认链', async () => {
    const w = await mountPage()

    // tasks: 编辑
    await openRowMenu(w)
    await clickMenuItem(/编辑|Edit/)
    expect(document.querySelector('#task-title')).toBeTruthy()
    clickDialogCancel()

    // tasks: 明细
    await openRowMenu(w)
    await clickMenuItem(/明细|Detail/)
    expect(document.body.textContent).toContain('First task')
    clickDialogCancel()

    // tasks: 删除(确认链)
    await openRowMenu(w)
    await clickMenuItem(/删除|Delete/)
    await flushPromises()
    expect(vi.mocked(rewardsApi.deleteTask)).toHaveBeenCalledWith(1)
    w.unmount()
  }, 60_000)
})
