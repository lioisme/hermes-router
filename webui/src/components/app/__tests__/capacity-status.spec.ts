import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { mountInHost } from '@/tests/host'
import type { ProviderCapacityStatus, ProviderCredential } from '@/api'
import { providerInstancesApi } from '@/api'
import CapacityStatus from '@/components/app/CapacityStatus.vue'
import ProviderCredentialsPanel from '@/components/app/ProviderCredentialsPanel.vue'
import CredentialsPage from '@/pages/user/CredentialsPage.vue'
import CredentialDetailPage from '@/pages/user/CredentialDetailPage.vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { ALL_LANGS, setLang, t } from '@/locales'
import { formatNumber } from '@/lib/money'
import { formatEpochSeconds } from '@/lib/format'
import { queryClient } from '@/lib/query'
import * as notify from '@/lib/notify'

const EPOCH = 1_800_000_000
const capacity: ProviderCapacityStatus = {
  max_concurrency: 5,
  max_concurrency_per_credential: 2,
  credential_cooldown_secs: 10,
  inflight: 4,
  credential_inflight: 1,
  cooldown_until: EPOCH + 10,
  observed_at: EPOCH,
}
const credential: ProviderCredential = {
  id: 'crd_capacity', instance_id: 'pi_capacity', instance_slug: 'capacity',
  instance_display_name: 'Capacity provider', driver_name: 'custom', channel_id: 1, channel_credential_id: 1,
  submitter_user_id: 'user-capacity', submitter_username: 'capacity', label: 'owned',
  auth_method: 'api_key', is_active: true, key_hint: '••••', kind: 'api_key', capacity,
}

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  setLang('zh')
})

describe('CapacityStatus (S05 G6 T3)', () => {
  it('缺快照不造0;实例/凭证取各自API计数和上限', () => {
    const missing = mount(CapacityStatus)
    expect(missing.text()).toBe(t('provider.capacityUnavailable'))
    expect(missing.text()).not.toContain('0')
    missing.unmount()
    const instance = mount(CapacityStatus, { props: { capacity, scope: 'instance' } })
    expect(instance.text()).toContain(`${formatNumber(4)} / ${formatNumber(5)}`)
    expect(instance.find('[data-testid="capacity-cooling"]').exists()).toBe(false)
    expect(instance.text()).toContain(formatEpochSeconds(capacity.observed_at))
    instance.unmount()
    const item = mount(CapacityStatus, { props: { capacity: { ...capacity, max_concurrency_per_credential: 0 }, compact: true } })
    expect(item.text()).toContain(`${formatNumber(1)} / ${t('provider.capacityUnlimited')}`)
    expect(item.text()).toContain(t('provider.capacityRuntimeScope'))
    item.unmount()
  })

  it('未来CD展示真实时间;时间到期不再显示冷却(无网络)', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(EPOCH * 1000)
    const wrapper = mount(CapacityStatus, { props: { capacity } })
    expect(wrapper.find('[data-testid="capacity-cooling"]').text()).toContain(formatEpochSeconds(EPOCH + 10))
    await vi.advanceTimersByTimeAsync(10_000)
    expect(wrapper.find('[data-testid="capacity-cooling"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('CD关闭或已过期不显示;超Date范围不抛RangeError', () => {
    vi.useFakeTimers()
    vi.setSystemTime(EPOCH * 1000)
    for (const snapshot of [
      { ...capacity, credential_cooldown_secs: 0 },
      { ...capacity, cooldown_until: EPOCH - 1 },
      { ...capacity, cooldown_until: null },
    ]) {
      const wrapper = mount(CapacityStatus, { props: { capacity: snapshot } })
      expect(wrapper.find('[data-testid="capacity-cooling"]').exists()).toBe(false)
      wrapper.unmount()
    }
    const wrapper = mount(CapacityStatus, { props: { capacity: { ...capacity, cooldown_until: Number.MAX_SAFE_INTEGER } } })
    expect(wrapper.find('[data-testid="capacity-cooling"]').text()).toContain(t('provider.capacityTimeUnavailable'))
    wrapper.unmount()
  })

  it('五语状态与两503码译文都有料', () => {
    vi.useFakeTimers()
    vi.setSystemTime(EPOCH * 1000)
    for (const locale of ALL_LANGS) {
      setLang(locale)
      const wrapper = mount(CapacityStatus, { props: { capacity } })
      expect(wrapper.text()).toContain(t('provider.capacityCredentialInflight'))
      expect(wrapper.text()).toContain(t('provider.capacityObservedAt'))
      expect(wrapper.text()).toContain(t('provider.capacityRuntimeScope'))
      expect(t('errCodes.provider_capacity_exhausted')).toContain('503')
      expect(t('errCodes.provider_credential_cooling')).toContain('503')
      wrapper.unmount()
    }
  })

  // UNBIQUADIUM D3(WO-122 令⑥):凭证**状态列只留开关** —— 列表行不再渲染
  // CapacityStatus(容量留详情弹层/详情页);本组拆分:detail 保持容量呈现断言,
  // admin/list 改为「行内零容量渲染 + capacity 数据仍随 DTO 单源下发」。
  it.each(['admin', 'list'] as const)('%s:状态列只留开关(行内零容量渲染);capacity 仍随 DTO 下发且读失败不出现虚假计数', async (mode) => {
    vi.spyOn(providerInstancesApi, 'allCredentialsPaged').mockResolvedValue({ provider_credentials: [credential], total: 1 })
    vi.spyOn(providerInstancesApi, 'myCredentialsPaged').mockResolvedValue({ provider_credentials: [credential], total: 1 })
    vi.spyOn(providerInstancesApi, 'credential').mockResolvedValue(credential)
    vi.spyOn(providerInstancesApi, 'credentialMetrics').mockResolvedValue({ metrics: {
      calls: 0, success_count: 0, error_count: 0, success_rate: 0, prompt_tokens: 0,
      completion_tokens: 0, total_tokens: 0, cached_tokens: 0, cost_micros: 0,
      ttft_p50_ms: null, ttft_p95_ms: null, latency_p50_ms: null, latency_p95_ms: null,
      last_used_at: null, last_error_code: null,
    } })
    vi.spyOn(providerInstancesApi, 'list').mockResolvedValue({ provider_instances: [], total: 0 })
    vi.spyOn(providerInstancesApi, 'userInstances').mockResolvedValue([])
    vi.spyOn(providerInstancesApi, 'drivers').mockResolvedValue([])
    vi.spyOn(notify, 'notifyError').mockImplementation(() => {})
    const router = createRouter({ history: createMemoryHistory(), routes: [
      { path: '/credentials/:id', component: CredentialDetailPage },
      { path: '/credentials', component: CredentialsPage },
    ] })
    await router.push('/credentials/crd_capacity')
    const wrapper = mountInHost(mode === 'admin' ? ProviderCredentialsPanel : mode === 'list' ? CredentialsPage : CredentialDetailPage, {
      global: { plugins: [router], stubs: { PageHeader: true } },
    })
    await flushPromises()
    // 状态列只留开关:行内零 CapacityStatus / 零容量徽标文本
    await vi.waitFor(() => expect(wrapper.findComponent(CapacityStatus).exists()).toBe(false))
    expect(wrapper.text()).not.toContain(`${formatNumber(1)} / ${formatNumber(2)}`)
    const key = queryClient.getQueryCache().findAll().find((query) =>
      mode === 'list' ? query.queryKey[0] === 'radium-user-credentials'
        : (query.state.data as { provider_credentials?: typeof credential[] })?.provider_credentials?.[0]?.id === credential.id)?.queryKey
    expect(key).toBeDefined()
    const query = queryClient.getQueryCache().find({ queryKey: key! })!
    // runtime 容量数据仍随凭证 DTO 单源下发(不反查实例 config)
    expect((query.state.data as { provider_credentials: typeof credential[] }).provider_credentials[0]!.capacity).toEqual(capacity)
    expect(query.observers[0]!.options.refetchInterval).toBe(30000)
    expect(query.observers[0]!.options.refetchIntervalInBackground).toBe(false)
    const method = mode === 'admin' ? 'allCredentialsPaged' : 'myCredentialsPaged'
    vi.mocked(providerInstancesApi[method]).mockRejectedValueOnce(new Error('runtime read failed'))
    vi.spyOn(notify, 'notifyFromApiError').mockImplementation(() => {})
    await queryClient.refetchQueries({ queryKey: key, exact: true })
    await flushPromises()
    // 读失败不保留虚假计数:行内依旧零容量渲染
    expect(wrapper.findComponent(CapacityStatus).exists()).toBe(false)
    expect(wrapper.find('[data-testid="capacity-unavailable"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="capacity-cooling"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('detail:本人凭证runtime直取capacity,不反查实例config;读失败不保留虚假计数', async () => {
    vi.spyOn(providerInstancesApi, 'allCredentialsPaged').mockResolvedValue({ provider_credentials: [credential], total: 1 })
    vi.spyOn(providerInstancesApi, 'myCredentialsPaged').mockResolvedValue({ provider_credentials: [credential], total: 1 })
    vi.spyOn(providerInstancesApi, 'credential').mockResolvedValue(credential)
    vi.spyOn(providerInstancesApi, 'credentialMetrics').mockResolvedValue({ metrics: {
      calls: 0, success_count: 0, error_count: 0, success_rate: 0, prompt_tokens: 0,
      completion_tokens: 0, total_tokens: 0, cached_tokens: 0, cost_micros: 0,
      ttft_p50_ms: null, ttft_p95_ms: null, latency_p50_ms: null, latency_p95_ms: null,
      last_used_at: null, last_error_code: null,
    } })
    vi.spyOn(providerInstancesApi, 'list').mockResolvedValue({ provider_instances: [], total: 0 })
    vi.spyOn(providerInstancesApi, 'userInstances').mockResolvedValue([])
    vi.spyOn(providerInstancesApi, 'drivers').mockResolvedValue([])
    vi.spyOn(notify, 'notifyError').mockImplementation(() => {})
    const router = createRouter({ history: createMemoryHistory(), routes: [
      { path: '/credentials/:id', component: CredentialDetailPage },
      { path: '/credentials', component: CredentialsPage },
    ] })
    await router.push('/credentials/crd_capacity')
    const wrapper = mountInHost(CredentialDetailPage, {
      global: { plugins: [router], stubs: { PageHeader: true } },
    })
    await flushPromises()
    await vi.waitFor(() => expect(wrapper.findComponent(CapacityStatus).exists()).toBe(true))
    expect(wrapper.findComponent(CapacityStatus).props('capacity')).toEqual(capacity)
    expect(wrapper.findComponent(CapacityStatus).text()).toContain(`${formatNumber(1)} / ${formatNumber(2)}`)
    const key = queryClient.getQueryCache().findAll().find((query) =>
      query.queryKey[0] === 'radon-credential')?.queryKey
    expect(key).toBeDefined()
    const query = queryClient.getQueryCache().find({ queryKey: key! })!
    expect(query.observers[0]!.options.refetchInterval).toBe(5000)
    expect(query.observers[0]!.options.refetchIntervalInBackground).toBe(false)
    vi.mocked(providerInstancesApi.credential).mockRejectedValueOnce(new Error('runtime read failed'))
    vi.spyOn(notify, 'notifyFromApiError').mockImplementation(() => {})
    await queryClient.refetchQueries({ queryKey: key, exact: true })
    await flushPromises()
    expect(wrapper.find('[data-testid="capacity-unavailable"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="capacity-cooling"]').exists()).toBe(false)
    wrapper.unmount()
  })
})
