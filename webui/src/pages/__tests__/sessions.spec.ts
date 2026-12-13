import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h as render } from 'vue'
import { TooltipProvider } from '@/components/ui/tooltip'
import SessionsPage from '@/pages/SessionsPage.vue'
import { authApi } from '@/api'
import { notifySuccess } from '@/lib/notify'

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
      revokeSessions: vi.fn(async () => ({
        results: [{ id: 's-other', ok: true }],
        succeeded: 1,
        failed: 0,
      })),
    },
  }
})

function mountPage() {
  return mount(defineComponent({
    setup: () => () => render(TooltipProvider, null, { default: () => render(SessionsPage) }),
  }))
}

beforeEach(() => {
  vi.mocked(notifySuccess).mockClear()
  vi.mocked(authApi.revokeSessions).mockClear()
})

describe('SessionsPage', () => {
  it('lists UA/IP and marks the current session', async () => {
    const wrapper = mountPage()
    await flushPromises()
    const list = wrapper.get('[data-testid="sessions-list"]')
    expect(list.text()).toContain('Chrome on macOS')
    expect(list.text()).toContain('Safari on iPhone')
    expect(list.text()).toContain('127.0.0.1')
    expect(wrapper.findAll('[data-testid^="sessions-select-"]')).toHaveLength(2)
  })

  it('revokes selected sessions through the batch endpoint', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.get('[data-testid="sessions-select-s-other"]').trigger('click')
    await wrapper.get('[data-testid="sessions-revoke"]').trigger('click')
    await flushPromises()
    expect(vi.mocked(authApi.revokeSessions)).toHaveBeenCalledWith(['s-other'], 'revoke')
    expect(vi.mocked(notifySuccess)).toHaveBeenCalled()
  })

  it('deletes selected sessions and reports success', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.get('[data-testid="sessions-select-s-other"]').trigger('click')
    await wrapper.get('[data-testid="sessions-delete"]').trigger('click')
    await flushPromises()
    expect(vi.mocked(authApi.revokeSessions)).toHaveBeenCalledWith(['s-other'], 'delete')
    expect(vi.mocked(notifySuccess)).toHaveBeenCalledWith('sessions.deletedOk')
  })
})
