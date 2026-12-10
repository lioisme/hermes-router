import { flushPromises } from '@vue/test-utils'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import BillingPage from '@/pages/BillingPage.vue'
import UsageAdminPage from '@/pages/console/UsageAdminPage.vue'
import { TOKEN_SERIES } from '@/lib/domain/trend'
import { t } from '@/locales'

/**
 * STRATUM_V1 D3(业主要求③:「账单、全局用量界面等的列表项目的对话框中显示的是
 * 完整的**数据信息**」)—— 本令**否决** OBSIDIAN_V2 D6 的「弹窗只留行内没有的」口径。
 *
 * 判据 = 框内出现的**名字集合**覆盖该行 DTO 的可见字段(不是数标签个数):
 * ① 两页弹窗都含四枚 Token 指标(名与取值器直接吃 `TOKEN_SERIES`,禁第二份词表);
 * ② 延迟 / 首 Token / 费用 / 状态 / 时间 / 模型 / 密钥 / 客户端 IP / Request ID /
 *    失败原因 各自成名成行(V28 一名一值);
 * ③ 上游归因(上游模型 / 厂商 / 上游凭据)**只**出现在管理端 —— 用户面出参已由
 *    服务端白名单投影剥离内部编号与上游路由字段(Q4 拍板 + R15 口径)。
 */

const ROW = {
  id: 11,
  request_id: 'req-abc-001',
  api_key_name: 'sk-ci-key',
  virtual_model_name: 'gpt-acme-mini',
  physical_model_name: 'acme/mini-2',
  channel_slug: 'acme-cn',
  credential_label: 'pool-a',
  username: 'alice',
  prompt_tokens: 120,
  completion_tokens: 34,
  total_tokens: 154,
  cached_tokens: 20,
  client_ip: '203.0.113.7',
  record_type: 'consumption',
  list: 0.005,
  multiplier: 0.9,
  quote: 0.0045,
  paid: 0.0042,
  received: null,
  unbilled: 0.0003,
  settlement_status: 'partial_unbilled',
  counterparty: 'platform',
  latency_ms: 910,
  ttft_ms: 210,
  status: 'error',
  error_message: 'upstream exploded',
  created_at: '2026-09-23T00:00:00Z',
}

vi.mock('vue-router', () => ({
  // UNTRITRIUM 批3 C1(WO-131 T2 令②):详情 Dialog 随载体入 logs Tab(非缺省 board)
  // ⇒ 深链 ?view=logs 挂载即落该 Tab,行点击/弹层断言才可达。账单页不读 query,不受影响。
  useRoute: () => ({ params: {}, query: { view: 'logs' } }),
  useRouter: () => ({ replace: vi.fn() }),
}))

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  const zero = {
    calls: 0, prompt_tokens: 0, completion_tokens: 0, total_tokens: 0,
    cached_tokens: 0, success_count: 0, error_count: 0, success_rate: 0,
    active_days: 0, cost: 0, by_model: [],
  }
  return {
    ...original,
    usageAdminApi: {
      ...original.usageAdminApi,
      usageSummary: vi.fn(() => Promise.resolve(zero)),
      usageDaily: vi.fn(() => Promise.resolve({ object: 'list', granularity: 'day', points: [], total: 0 })),
      usageTimeseriesRange: vi.fn(() => Promise.resolve({ object: 'list', granularity: 'day', points: [], total: 0 })),
      usageLogs: vi.fn(() => Promise.resolve({ items: [ROW], total: 1, page: 1, page_size: 20 })),
    },
    virtualModelsApi: {
      ...original.virtualModelsApi,
      virtualModels: vi.fn(() => Promise.resolve({ virtual_models: [], total: 0, page: 1, page_size: 100 })),
    },
    gatewayApi: {
      ...original.gatewayApi,
      models: vi.fn(() => Promise.resolve({ data: [] })),
      usageSummary: vi.fn(() => Promise.resolve(zero)),
      usageLogs: vi.fn(() => Promise.resolve({ items: [ROW], total: 1, page: 1, page_size: 20 })),
    },
  }
})

/** 打开弹层后的正文(Detail 经 Portal 挂 body) */
function dialogText() {
  return document.body.querySelector('[data-slot="dialog-content"]')?.textContent ?? ''
}

const METRIC_LABELS = [
  t('metrics.time'),
  t('metrics.status'),
  t('metrics.latency'),
  t('metrics.cost'),
  t('billing.columnTtft'),
  t('logs.detailRequestId'),
  t('logs.detailError'),
  ...TOKEN_SERIES.map(s => t(s.label)),
]

describe('列表行详情对话框 = 完整信息面 (STRATUM D3 / 要求③)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    document.body.innerHTML = ''
  })

  it('全局用量(管理端):全列出名,含上游归因三维', async () => {
    setActivePinia(createPinia())
    const w = mountInHost(UsageAdminPage, { global: { stubs: { Transition: true } } })
    await flushPromises()
    await w.findAll('tbody tr')[0]!.trigger('click')

    const text = dialogText()
    for (const label of METRIC_LABELS) expect(text, `缺指标「${label}」`).toContain(label)
    for (const label of [
      t('adminUsage.columnUser'),
      t('adminUsage.columnModel'),
      t('adminUsage.columnUpstreamModel'),
      t('adminUsage.columnVendor'),
      t('adminUsage.columnCredential'),
      t('adminUsage.columnClientIp'),
    ]) {
      expect(text, `缺维度「${label}」`).toContain(label)
    }
    // 真值随行(不是只有名字):上游模型 wire 名 + 错误正文
    expect(text).toContain(ROW.physical_model_name)
    expect(text).toContain(ROW.error_message)
    w.unmount()
  })

  it('账单(用户端):有意义全集,但内部编号与上游归因不上面', async () => {
    setActivePinia(createPinia())
    const w = mountInHost(BillingPage)
    await flushPromises()
    await w.get('[data-testid="model-call-row"]').trigger('click')

    const text = dialogText()
    for (const label of METRIC_LABELS) expect(text, `缺指标「${label}」`).toContain(label)
    for (const label of [t('billing.columnKeyName'), t('billing.columnModel'), t('billing.columnClientIp')]) {
      expect(text, `缺维度「${label}」`).toContain(label)
    }
    // 机制面禁上用户面:标题不再显 `#11`,也不出现上游模型/厂商/凭据名
    expect(text).not.toContain(`#${ROW.id}`)
    expect(text).not.toContain(ROW.physical_model_name)
    expect(text).not.toContain(ROW.channel_slug)
    w.unmount()
  })
})
