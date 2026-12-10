import { describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import App from '@/App.vue'
import { notifyError } from '@/lib/notify'

const { isReady } = vi.hoisted(() => ({ isReady: vi.fn<() => Promise<void>>() }))

vi.mock('vue-router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('vue-router')>()),
  useRouter: () => ({ isReady }),
}))
vi.mock('@/lib/notify', () => ({ notifyError: vi.fn() }))
vi.mock('@/lib/components', () => ({
  LoadingOverlay: { name: 'LoadingOverlay', props: { active: Boolean }, template: '<div />' },
}))
vi.mock('@/stores/public-config', () => ({
  usePublicConfigStore: () => ({ siteAvatarUrl: '' }),
}))
vi.mock('@/lib/favicon', () => ({ applyFavicon: vi.fn() }))

describe('App 启动失败', () => {
  it('router.isReady 拒绝时通知原始错误并关闭 LoadingOverlay', async () => {
    const error = new Error('router boot failed')
    let rejectReady!: (reason: Error) => void
    isReady.mockReturnValue(new Promise<void>((_resolve, reject) => { rejectReady = reject }))
    const wrapper = mount(App, {
      global: {
        stubs: {
          TooltipProvider: { template: '<div data-testid="tooltip-provider"><slot /></div>' },
          RouterView: true,
          LoadingOverlay: true,
          Toaster: true,
          ConfirmHost: true,
          AnnouncementPopupHost: true,
        },
      },
    })
    try {
      const provider = wrapper.find('[data-testid="tooltip-provider"]')
      const overlay = provider.findComponent({ name: 'LoadingOverlay' })
      expect(overlay.props('active')).toBe(true)
      rejectReady(error)
      await flushPromises()
      expect(isReady).toHaveBeenCalledTimes(1)
      expect(notifyError).toHaveBeenCalledExactlyOnceWith(error)
      expect(overlay.props('active')).toBe(false)
    }
    finally {
      wrapper.unmount()
    }
  })
})
