import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import type { CallLogDto } from '@/api'
import { setLang } from '@/locales'
import ModelCallsCard from '../ModelCallsCard.vue'

function call(phase: CallLogDto['phase'], recordType: CallLogDto['record_type'] = 'consumption'): CallLogDto {
  return {
    id: 1, request_id: 'single-record', api_key_name: 'test-key',
    record_type: recordType, phase, attempt_no: recordType === 'production' ? 1 : 0,
    status: phase ? null : 'success', finished_at: phase ? null : '2026-11-10T00:00:02Z',
    started_at_source: 'captured', started_at: '2026-11-10T00:00:00Z',
    created_at: '2026-11-10T00:00:00Z', virtual_model_name: 'test-model',
    prompt_tokens: 10, completion_tokens: 5, total_tokens: 15, cached_tokens: 0,
    list: phase ? null : 0.01, quote: phase ? 0 : 0.01, multiplier: 1,
    latency_ms: phase ? null : 2000, ttft_ms: null, duration_ms: 2000,
    http_status: phase ? null : 200, error_message: null, client_ip: '192.0.2.1',
    billing_mode: 'per_request', reasoning_effort: 'high', request_path: '/v1/chat/completions',
  }
}

function render(log: CallLogDto) {
  setLang('zh')
  return mount(ModelCallsCard, {
    props: { logs: [log], loadedOnce: true },
    global: { stubs: {
      StackTable: { template: '<table><slot /></table>' },
      AppTooltip: { template: '<span><slot /></span>' },
      ModelIcon: true, TruncatedText: { props: ['text'], template: '<span>{{ text }}</span>' },
      UserKeyCell: true, TokenUsageCell: true, AmountPair: true, LatencyCell: true,
      LoadingOverlay: true, MorphIcon: true,
    } },
  })
}

describe('单表调用记录呈现', () => {
  it('进行时仅一个类型徽标，尽力显示已知参数', () => {
    const wrapper = render(call('requesting', 'production'))
    expect(wrapper.findAll('[data-testid="call-record-type"]')).toHaveLength(1)
    expect(wrapper.get('[data-testid="call-record-type"]').text()).toContain('生产')
    expect(wrapper.get('[data-testid="call-status-badge"]').text()).toContain('请求中')
    expect(wrapper.text()).toContain('按次')
    expect(wrapper.text()).toContain('high')
    expect(wrapper.text()).toContain('192.0.2.1')
    expect(wrapper.find('[data-testid="model-call-inflight-row"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('同一行从进行时更新为终态，不拼额外历史行', async () => {
    const wrapper = render(call('responding'))
    await wrapper.setProps({ logs: [call(null)] })
    expect(wrapper.findAll('[data-testid="model-call-row"]')).toHaveLength(1)
    expect(wrapper.get('[data-testid="call-status-badge"]').text()).toContain('200')
    expect(wrapper.findAll('[data-testid="call-record-type"]')).toHaveLength(1)
    wrapper.unmount()
  })
})
