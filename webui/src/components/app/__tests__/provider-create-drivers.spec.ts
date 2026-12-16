import { flushPromises } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import type { ProviderDriver } from '@/api'

/**
 * T9(2026-12-15 令⑨):驱动目录 = 运行时 registry —— 新建网格必须渲染接口返回的
 * 全部驱动(含 lingxi2api/codearts2api),并对「已有实例引用但未链接」显式告警。
 */
function driver(name: string): ProviderDriver {
  return {
    name,
    display_name: name,
    description: `${name} driver`,
    protocols: ['openai_completions'],
    credential_acquisition: ['api_key'],
    account_kinds: ['key'],
    form_schema: [],
    credential_schema: [],
  } as unknown as ProviderDriver
}

const drivers = [driver('lingxi2api'), driver('codearts2api'), driver('openai')]

vi.mock('vue-router', () => ({
  useRoute: () => ({ query: {} }),
  useRouter: () => ({ replace: vi.fn(), push: vi.fn() }),
}))

vi.mock('@/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/api')>()
  return {
    ...actual,
    providerInstancesApi: {
      driverCatalog: vi.fn(async () => ({
        drivers,
        total: drivers.length,
        unlinked_drivers: ['legacy-driver'],
      })),
      create: vi.fn(),
    },
  }
})

vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
}))

import ProviderCreatePage from '@/pages/console/ProviderCreatePage.vue'

describe('ProviderCreatePage driver grid (T9)', () => {
  it('renders every driver returned by the catalog, including new bundles', async () => {
    const w = mountInHost(ProviderCreatePage, {
      global: {
        stubs: {
          RouterLink: { template: '<a data-stub="router-link"><slot /></a>' },
        },
      },
    })
    await flushPromises()
    expect(w.find('[data-testid="driver-lingxi2api"]').exists()).toBe(true)
    expect(w.find('[data-testid="driver-codearts2api"]').exists()).toBe(true)
    expect(w.find('[data-testid="driver-openai"]').exists()).toBe(true)
    w.unmount()
  })

  it('warns about drivers referenced by instances but not linked', async () => {
    const w = mountInHost(ProviderCreatePage, {
      global: {
        stubs: {
          RouterLink: { template: '<a data-stub="router-link"><slot /></a>' },
        },
      },
    })
    await flushPromises()
    const warning = w.get('[data-testid="driver-unlinked-warning"]')
    expect(warning.text()).toContain('legacy-driver')
    w.unmount()
  })
})
