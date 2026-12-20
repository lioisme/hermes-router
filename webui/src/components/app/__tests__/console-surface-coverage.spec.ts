/**
 * Coverage ratchet: console surface smoke coverage for panels that have no dedicated
 * spec yet. Each case mounts the real component with pending API calls, so setup and
 * loading templates execute without inventing server responses. Behaviour contracts
 * remain in the dedicated page/panel specs.
 */
import { describe, expect, it, vi } from 'vitest'
import type { Component } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { mountInHost } from '@/tests/host'

const pending = () => new Promise(() => {})

const apiMock = vi.hoisted(() => {
  const p = () => new Promise(() => {})
  return {
    settingsApi: { settings: vi.fn(p), updateSettings: vi.fn(p) },
    legalApi: { adminState: vi.fn(p), update: vi.fn(p) },
    paymentApi: { orders: vi.fn(p), cancel: vi.fn(p) },
    reservedNamesApi: { groups: vi.fn(p), create: vi.fn(p), update: vi.fn(p), remove: vi.fn(p) },
    maintenanceApi: {
      status: vi.fn(p),
      exportDb: vi.fn(p),
      importDb: vi.fn(p),
      archiveStatus: vi.fn(p),
      runArchive: vi.fn(p),
      archiveRuns: vi.fn(p),
      archiveDownload: vi.fn(p),
      archiveBatchDelete: vi.fn(p),
    },
    announcementsApi: { adminList: vi.fn(p) },
  }
})

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return { ...original, ...apiMock }
})
vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifyErrorText: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
}))
vi.mock('@/lib/markdown', () => ({ renderMarkdownHtml: (s: string) => `<p>${s}</p>` }))

import BillingHoldCard from '@/components/console/BillingHoldCard.vue'
import ConfirmHost from '@/components/app/ConfirmHost.vue'
import DataMaintenanceCard from '@/components/console/DataMaintenanceCard.vue'
import FooterSettingsCard from '@/components/console/FooterSettingsCard.vue'
import IdentificationPanel from '@/components/app/IdentificationPanel.vue'
import IdentityIcon from '@/components/app/IdentityIcon.vue'
import LegalDocument from '@/components/app/LegalDocument.vue'
import LegalSettingsCard from '@/components/console/LegalSettingsCard.vue'
import MailPolicyCard from '@/components/console/MailPolicyCard.vue'
import MarketingConditionEditor from '@/components/app/MarketingConditionEditor.vue'
import PaymentOrdersCard from '@/components/app/PaymentOrdersCard.vue'
import PaymentSettingsCard from '@/components/console/PaymentSettingsCard.vue'
import ReservedUsernamesCard from '@/components/console/ReservedUsernamesCard.vue'

const router = createRouter({ history: createMemoryHistory(), routes: [] })
const adapter = {
  list: () => pending(),
  create: () => pending(),
  update: () => pending(),
  remove: () => pending(),
} as never

const cases: Array<[string, Component, Record<string, unknown>]> = [
  ['LegalDocument', LegalDocument, { title: 'Terms', content: '# Terms' }],
  ['ConfirmHost', ConfirmHost, {}],
  ['BillingHoldCard', BillingHoldCard, {}],
  ['IdentityIcon/client', IdentityIcon, { domain: 'client', name: 'claude', label: 'Claude' }],
  ['IdentityIcon/email', IdentityIcon, { domain: 'email', name: 'gmail', label: 'Gmail' }],
  ['PaymentSettingsCard', PaymentSettingsCard, {}],
  ['MailPolicyCard', MailPolicyCard, {}],
  ['LegalSettingsCard', LegalSettingsCard, {}],
  ['DataMaintenanceCard', DataMaintenanceCard, {}],
  ['FooterSettingsCard', FooterSettingsCard, {}],
  ['ReservedUsernamesCard', ReservedUsernamesCard, {}],
  ['PaymentOrdersCard', PaymentOrdersCard, {}],
  [
    'MarketingConditionEditor',
    MarketingConditionEditor,
    {
      drivers: [],
      providers: [],
      clients: [],
      instances: [],
      models: [],
      addLabel: 'Add',
      modelValue: null,
    },
  ],
  ['IdentificationPanel', IdentificationPanel, { adapter }],
]

describe('console surface coverage', () => {
  for (const [name, component, props] of cases) {
    it(`${name} mounts with pending data`, () => {
      const wrapper = mountInHost(component, {
        props,
        global: { plugins: [router] },
      })
      expect(wrapper.exists()).toBe(true)
      wrapper.unmount()
    })
  }
})
