import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h as render } from 'vue'
import { TooltipProvider } from '@/components/ui/tooltip'
import SessionsPage from '@/pages/SessionsPage.vue'
import { authApi } from '@/api'
import { notifyBatchResult, notifySuccess } from '@/lib/notify'
import { t } from '@/locales'

const sessions = [
  {
    id: 's-current',
    user_agent: 'Chrome on macOS',
    ip: '127.0.0.1',
    created_at: 1_700_000_000,
    last_seen_at: 1_700_000_100,
    expires_at: 1_700_600_000,
    revoked_at: null,
    revoked_reason: '',
    current: true,
    active: true,
  },
  {
    id: 's-other',
    user_agent: 'Safari on iPhone',
    ip: '10.0.0.2',
    created_at: 1_700_000_000,
    last_seen_at: 1_700_000_200,
    expires_at: 1_700_600_000,
    revoked_at: null,
    revoked_reason: '',
    current: false,
    active: true,
  },
]

vi.mock('@/lib/notify', async (importOriginal) => ({
  ...await importOriginal<typeof import('@/lib/notify')>(),
  notifySuccess: vi.fn(),
  notifyBatchResult: vi.fn(),
}))

vi.mock('@/composables/useConfirm', () => ({
  useConfirm: () => ({ ask: vi.fn(async () => true) }),
}))

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    authApi: {
      ...original.authApi,
      sessions: vi.fn(async () => ({ object: 'list', data: sessions, total: sessions.length })),
      revokeSessions: vi.fn(async (_ids: string[], op: 'revoke' | 'delete') => ({
        results: [{ id: 's-other', ok: true }],
        succeeded: 1,
        failed: 0,
        op,
      })),
    },
  }
})

function mountPage() {
  return mount(defineComponent({
    setup: () => () => render(TooltipProvider, null, { default: () => render(SessionsPage) }),
  }))
}

function buttonByText(wrapper: ReturnType<typeof mountPage>, text: string) {
  const button = wrapper.findAll('button').find(b => b.text().includes(text))
  if (!button) throw new Error(`button not found: ${text}`)
  return button
}

beforeEach(() => {
  vi.mocked(notifySuccess).mockClear()
  vi.mocked(notifyBatchResult).mockClear()
  vi.mocked(authApi.revokeSessions).mockClear()
})

describe('SessionsPage standard table', () => {
  it('lists UA/IP/status in a table and marks the current session', async () => {
    const wrapper = mountPage()
    await flushPromises()
    const list = wrapper.get('[data-testid="sessions-list"]')
    expect(list.text()).toContain('Chrome on macOS')
    expect(list.text()).toContain('Safari on iPhone')
    expect(list.text()).toContain('127.0.0.1')
    expect(list.text()).toContain(t('sessions.current'))
    expect(wrapper.findAll('[data-testid^="sessions-select-s-"]')).toHaveLength(2)
    expect(wrapper.find('table').exists()).toBe(true)
  })

  it('renders an overlong IP through the truncation component', async () => {
    const longIp = '2001:db8:abcd:0012:0000:0000:0000:0001'
    const original = sessions[0]!.ip
    sessions[0]!.ip = longIp
    try {
      const wrapper = mountPage()
      await flushPromises()
      const cell = wrapper.get('[data-testid="sessions-ip"]')
      expect(cell.text()).toBe(longIp)
      expect(cell.classes()).toContain('truncate')
    } finally {
      sessions[0]!.ip = original
    }
  })

  it('select-all checks every row and the toolbar reports the count', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.get('[data-testid="sessions-select-all"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain(t('batch.selected', { n: 2 }))
  })

  it('revokes selected sessions through the batch endpoint', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.get('[data-testid="sessions-select-s-other"]').trigger('click')
    await buttonByText(wrapper, t('sessions.revokeSelected')).trigger('click')
    await flushPromises()
    expect(vi.mocked(authApi.revokeSessions)).toHaveBeenCalledWith(['s-other'], 'revoke')
    expect(vi.mocked(notifyBatchResult)).toHaveBeenCalledWith(expect.objectContaining({ succeeded: 1, failed: 0 }))
  })

  it('deletes selected sessions and reports the batch result', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.get('[data-testid="sessions-select-s-other"]').trigger('click')
    await buttonByText(wrapper, t('sessions.deleteSelected')).trigger('click')
    await flushPromises()
    expect(vi.mocked(authApi.revokeSessions)).toHaveBeenCalledWith(['s-other'], 'delete')
    expect(vi.mocked(notifyBatchResult)).toHaveBeenCalledWith(expect.objectContaining({ succeeded: 1, failed: 0 }))
  })
})
