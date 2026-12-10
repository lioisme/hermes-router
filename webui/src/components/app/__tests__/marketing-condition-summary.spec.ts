import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'

vi.mock('@/stores/public-config', () => ({
  usePublicConfigStore: () => ({ oauthProviderLabel: (id: string) => id }),
}))

import MarketingConditionSummary from '@/components/app/MarketingConditionSummary.vue'

const progress = { known: true, current: 1, target: 2 }

function mountCondition(params: Record<string, unknown>, labels?: Record<string, string>, description?: string) {
  return mountInHost(MarketingConditionSummary, {
    props: {
      prefix: 'gate',
      conditions: [{ kind: 'token_usage', params, labels, description, progress, passed: true }],
    },
  })
}

describe('MarketingConditionSummary model_id 维度标签 (WO-166 令⑪)', () => {
  it('model_id 不裸拼:带 marketing.field.model 维度标签', () => {
    const w = mountCondition({ model_id: 42 }, { model_id: 'GPT-4o' })
    const text = w.text()
    expect(text).toContain(`${t('marketing.field.model')}: GPT-4o`)
    // 原始数字 ID 不得作为裸值出现在摘要里
    expect(text).not.toMatch(/(^|[\s,])42([\s,]|$)/)
    w.unmount()
  })

  it('无可读标签时整条省略,不显示裸 ID', () => {
    const w = mountCondition({ model_id: 42 })
    expect(w.text()).not.toContain('42')
    w.unmount()
  })

  it('门槛 description 渲染为标签/进度下方的 muted 小字(v25)', () => {
    const w = mountCondition({}, undefined, '消耗满 1000 Token 即达成')
    expect(w.text()).toContain('消耗满 1000 Token 即达成')
    w.unmount()
  })
})
