import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
import { providerInstancesApi } from '@/api'
import type { ProviderDriver, ProviderInstance } from '@/api'
import ProviderConfigForm from '@/components/app/ProviderConfigForm.vue'
import DriverConfigForm from '@/components/app/DriverConfigForm.vue'
import NumberInput from '@/components/app/NumberInput.vue'
import { NumberField } from '@/components/ui/number-field'
import ProviderCreatePage from '@/pages/console/ProviderCreatePage.vue'
import ProviderConfigPage from '@/pages/console/ProviderConfigPage.vue'
import { ALL_LANGS, setLang, t } from '@/locales'
import * as notify from '@/lib/notify'
import type { ProviderFormState } from '@/lib/providerForm'
import { formStateFromInstance, initialFormState, PROVIDER_CAPACITY_KEYS } from '@/lib/providerForm'

/**
 * ACTINIUM_V1 D5:配置表单**双模一致**的结构判据(任务书 AC-09/AC-10/AC-11)。
 *
 * 业主令③逐字:「添加提供商实例的编辑配置界面和编辑配置已经创建好的是**同一个**
 * 配置编辑界面且要求**一模一样**,禁止是两种实现、两个形态」。
 *
 * 判据 = 同一件在 `create` / `edit` 两模式下渲染出的**结构骨架逐节点相等**
 * (允许差异只有:提交按钮文案、`data-mode`、驱动选择器可用性 —— V66 允许的三处)。
 */
const DRIVER: ProviderDriver = {
  name: 'opencode',
  display_name: 'OpenCode',
  protocols: ['openai-completions'],
  credential_acquisition: ['api_key'],
  account_kinds: [],
  credential_schema: [],
  form_schema: [
    { key: 'account_kind', label: 'Account kind', kind: 'text', required: false, default: 'zen' },
  ],
  defaults: {
    display_name: 'OpenCode',
    enabled: true,
    protocols: ['openai-completions'],
    endpoints: [
      { url: 'https://zen/v1', protocols: ['openai-completions'], enabled: true, preferred: true, account_kind: 'zen' },
    ],
  },
  icon_key: 'opencode',
}

/** 结构骨架 = 去掉 `data-mode`/文案后的节点路径与 class 序列。
 *
 * 令⑥(第一百一十九次)第 4 处允许差异:实例**业务 ID** 输入框在编辑态只读
 * (`disabled`)—— 数据不可变是行为契约,不是布局分叉;仅该 input 的 disabled
 * 属性在比较前归一,其余 disabled 语义仍参与比较。 */
function skeleton(html: string): string {
  return html
    .replace(/ data-mode="[^"]*"/g, '')
    .replace(/<input[^>]*id="provider-instance-id"[^>]*>/g, m => m
      .replace(' disabled=""', '')
      .replace(' disabled', '')
      .replace(/ value="[^"]*"/, ''))
    .replace(/>[^<>]*</g, '><')
    .replace(/\s+/g, ' ')
    .trim()
}

const mountMode = (mode: 'create' | 'edit') => mount(ProviderConfigForm, {
  props: {
    mode,
    driver: DRIVER,
    modelValue: mode === 'create'
      ? initialFormState(DRIVER)
      : formStateFromInstance({
          id: 'pi_zen',
          slug: 'opencode-1',
          display_name: 'OpenCode',
          driver_name: 'opencode',
          base_url: 'https://zen/v1',
          protocols: ['openai-completions'],
          config: { account_kind: 'zen' },
          is_active: true,
          endpoints: [
            { id: 9, base_url: 'https://zen/v1', priority: 100, is_active: true, protocols: ['openai-completions'], built_in: true },
          ],
        }),
  },
  global: { stubs: { RouterLink: { template: '<a><slot /></a>' } } },
})

describe('ProviderConfigForm(ACTINIUM D5)', () => {
  it('两模式渲染同一套骨架(令③「一模一样」)', () => {
    // `slug` 是**数据**差异(新建时还没有实例),按 V66 允许的差异面排除在结构比较外
    const create = mountMode('create')
    const edit = mountMode('edit')
    expect(skeleton(edit.html())).toBe(skeleton(create.html()))
    create.unmount()
    edit.unmount()
  })

  it('单卡:恰 1 枚 Card,提交位在该卡页脚(AMERICIUM D5 令⑤)', () => {
    for (const mode of ['create', 'edit'] as const) {
      const wrapper = mountMode(mode)
      expect(wrapper.findAll('[data-slot="card"]').length, `${mode}:只能有一个卡片板块`).toBe(1)
      const footer = wrapper.findAll('[data-slot="card-footer"] [data-testid="provider-config-submit"]')
      expect(footer.length, `${mode}:提交按钮必须在同一 Card 的页脚`).toBe(1)
      expect(
        wrapper.findAll('[data-slot="card-header"] [data-testid="provider-config-submit"]').length,
        `${mode}:卡头不得有提交钮`,
      ).toBe(0)
      wrapper.unmount()
    }
  })

  it('单卡内分区序固定:身份 → 传输/UA → 接入点 → 驱动参数 → 容量 → 高级', () => {
    const wrapper = mountMode('edit')
    const order = wrapper.findAll('[data-testid^="provider-section-"]').map(section => section.attributes('data-testid'))
    expect(order).toEqual([
      'provider-section-identity',
      'provider-section-transport',
      'provider-section-endpoints',
      'provider-section-driver-params',
      'provider-section-capacity',
      'provider-section-advanced',
    ])
    // 标题仍走 t() 单源
    expect(wrapper.text()).toContain(t('provider.endpointsTitle'))
    expect(wrapper.text()).toContain(t('provider.sectionDriverParams'))
    wrapper.unmount()
  })

  it.each(['create', 'edit'] as const)('%s:三格共用官方 NumberInput,stepSnapping=false,保存时禁静默钳值', (mode) => {
    const wrapper = mountMode(mode)
    const section = wrapper.find('[data-testid="provider-section-capacity"]')
    expect(section.findAll('[role="spinbutton"]')).toHaveLength(3)
    expect(section.html()).toContain('md:grid-cols-3')
    for (const input of wrapper.findAllComponents(NumberInput)) {
      expect(input.props('step')).toBe(1)
      expect(input.props('min')).toBeUndefined()
      expect(input.props('max')).toBeUndefined()
      expect(input.findComponent(NumberField).props('stepSnapping')).toBe(false)
    }
    wrapper.unmount()
  })

  it.each(PROVIDER_CAPACITY_KEYS)('%s:输入原数保留、清空删键,不抹其他配置', async (key) => {
    const wrapper = mountMode('edit')
    const capacity = wrapper.findAllComponents(NumberInput)[PROVIDER_CAPACITY_KEYS.indexOf(key)]!
    const config = { account_kind: 'zen', driver_extra: true, [key]: 8 }
    await wrapper.setProps({ modelValue: { ...wrapper.props('modelValue'), config } })
    const input = capacity.find('input')
    await input.setValue('1.5')
    await input.trigger('blur')
    const fractional = wrapper.emitted<ProviderFormState[]>('update:modelValue')!.at(-1)![0]!
    expect(fractional.config).toEqual({ ...config, [key]: 1.5 })
    await wrapper.setProps({ modelValue: fractional })
    await input.setValue('')
    await input.trigger('blur')
    const cleared = wrapper.emitted<ProviderFormState[]>('update:modelValue')!.at(-1)![0]!
    expect(key in cleared.config).toBe(false)
    expect(cleared.config).toEqual({ account_kind: 'zen', driver_extra: true })
    wrapper.unmount()
  })

  it('驱动配置变更保留容量键', async () => {
    const wrapper = mountMode('edit')
    const config = { account_kind: 'zen', max_concurrency: 8, max_concurrency_per_credential: 2, credential_cooldown_secs: 3 }
    await wrapper.setProps({ modelValue: { ...wrapper.props('modelValue'), config } })
    await wrapper.findComponent(DriverConfigForm).find('input').setValue('go')
    expect(wrapper.emitted<ProviderFormState[]>('update:modelValue')!.at(-1)![0]!.config).toEqual({ ...config, account_kind: 'go' })
    wrapper.unmount()
  })

  it('五语正文均呈现每凭证统一限制', () => {
    for (const locale of ALL_LANGS) {
      setLang(locale)
      const wrapper = mountMode('edit')
      const section = wrapper.find('[data-testid="provider-section-capacity"]')
      expect(section.text()).toContain(t('provider.capacityTitle'))
      expect(section.text()).toContain(t('provider.capacityMaxConcurrency'))
      expect(section.text()).toContain(t('provider.capacityPerCredential'))
      wrapper.unmount()
    }
    setLang('zh')
  })

  it('对外开放开关在创建与编辑两模式下都有独立语义', () => {
    for (const mode of ['create', 'edit'] as const) {
      const wrapper = mountMode(mode)
      expect(wrapper.find('#provider-public-access').exists(), `${mode}:对外开放开关`).toBe(true)
      expect(wrapper.text()).toContain('可见性')
      expect(wrapper.find('#provider-accepting-credentials').exists()).toBe(false)
      wrapper.unmount()
    }
  })

  it('接入点池、驱动声明区、高级兜底在两模式下都在', () => {
    for (const mode of ['create', 'edit'] as const) {
      const wrapper = mountMode(mode)
      expect(wrapper.find('[data-testid="endpoint-pool"]').exists(), `${mode}:接入点池`).toBe(true)
      expect(wrapper.text(), `${mode}:驱动声明字段`).toContain('Account kind')
      expect(wrapper.html(), `${mode}:高级只读 JSON`).toContain('account_kind')
      wrapper.unmount()
    }
  })

  it('提交事件由表单尾按钮发起(宿主只接 @submit,不各自实现保存逻辑)', async () => {
    const wrapper = mountMode('edit')
    await wrapper.find('[data-testid="provider-config-submit"]').trigger('click')
    expect(wrapper.emitted('submit')).toHaveLength(1)
    wrapper.unmount()
  })

  it('内置行 = 种子数据(PROTACTINIUM D2 令②):溯源标记在、地址可编辑、无锁定说明', () => {
    const wrapper = mountMode('edit')
    const row = wrapper.find('[data-testid="endpoint-row-0"]')
    // 溯源标注(非阻断)仍在
    expect(row.attributes('data-builtin')).toBeDefined()
    expect(wrapper.text()).not.toContain('endpointBuiltinLocked')
    // 地址输入可用(禁用态退役);disabled 只随 submitting 联动
    expect(row.find('input#endpoint-url-0').attributes('disabled')).toBeUndefined()
    wrapper.unmount()
  })
})

const INSTANCE: ProviderInstance = {
  id: 'pi_zen',
  slug: 'opencode-1',
  display_name: 'OpenCode',
  driver_name: 'opencode',
  base_url: 'https://zen/v1',
  protocols: ['openai-completions'],
  config: { account_kind: 'zen', driver_extra: { keep: true } },
  is_active: true,
  endpoints: [
    { id: 9, base_url: 'https://zen/v1', priority: 100, is_active: true, protocols: ['openai-completions'], built_in: true },
  ],
}

afterEach(() => {
  vi.restoreAllMocks()
  setLang('zh')
})

async function mountSavePage(mode: 'create' | 'edit') {
  vi.spyOn(providerInstancesApi, 'drivers').mockResolvedValue([DRIVER])
  vi.spyOn(providerInstancesApi, 'driverCatalog').mockResolvedValue({
    drivers: [DRIVER],
    total: 1,
    unlinked_drivers: [],
  })
  vi.spyOn(providerInstancesApi, 'get').mockResolvedValue(INSTANCE)
  const create = vi.spyOn(providerInstancesApi, 'create').mockResolvedValue(INSTANCE)
  const update = vi.spyOn(providerInstancesApi, 'update').mockResolvedValue(INSTANCE)
  const warn = vi.spyOn(notify, 'notifyWarn').mockImplementation(() => {})
  vi.spyOn(notify, 'notifySuccess').mockImplementation(() => {})
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/console/providers/new', component: ProviderCreatePage },
      { path: '/console/providers/:id/config', component: ProviderConfigPage },
      { path: '/console/providers', component: { template: '<div />' } },
    ],
  })
  await router.push(mode === 'create' ? '/console/providers/new?driver=opencode' : '/console/providers/pi_zen/config')
  const wrapper = mount(mode === 'create' ? ProviderCreatePage : ProviderConfigPage, {
    global: { plugins: [router], stubs: { PageHeader: true } },
  })
  await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(ProviderConfigForm).exists()).toBe(true))
  const form = wrapper.findComponent(ProviderConfigForm)
  const setConfig = async (config: Record<string, unknown>) => {
    form.vm.$emit('update:modelValue', { ...form.props('modelValue'), id: INSTANCE.slug, config })
    await flushPromises()
  }
  return { wrapper, form, create, update, warn, setConfig }
}

describe('Provider capacity save guards (S05=G6 T1)', () => {
  it('运行态定时重取不覆盖未保存配置草稿', async () => {
    const page = await mountSavePage('edit')
    const config = { ...INSTANCE.config, max_concurrency: 123 }
    await page.setConfig(config)
    vi.spyOn(providerInstancesApi, 'get').mockResolvedValue({
      ...INSTANCE,
      capacity: { max_concurrency: 5, max_concurrency_per_credential: 2, credential_cooldown_secs: 0, inflight: 2, credential_inflight: 0, cooldown_until: null, observed_at: 1794207252 },
    })
    await vi.waitFor(() => expect(page.wrapper.find('[data-testid="capacity-status"]').text()).toContain('2 / 5'), { timeout: 32_000 })
    expect(page.form.props('modelValue').config).toEqual(config)
    page.wrapper.unmount()
  }, 35_000)
  it.each(['create', 'edit'] as const)('%s:保存非法容量必警告并阻止API,不静默修数', async (mode) => {
    const page = await mountSavePage(mode)
    for (const key of PROVIDER_CAPACITY_KEYS) {
      for (const value of [-1, 1.5, Number.MAX_SAFE_INTEGER + 1, NaN, Infinity, '2', null]) {
        await page.setConfig({ ...INSTANCE.config, [key]: value })
        page.warn.mockClear()
        await page.form.find('[data-testid="provider-config-submit"]').trigger('click')
        await flushPromises()
        expect(page.warn).toHaveBeenCalledWith('provider.capacityInvalid')
        expect(page.create).not.toHaveBeenCalled()
        expect(page.update).not.toHaveBeenCalled()
        expect(page.form.props('modelValue').config[key]).toBe(value)
      }
    }
    page.wrapper.unmount()
  })

  it.each(['create', 'edit'] as const)('%s:安全整数上界、0与缺省保存原样透传driver config', async (mode) => {
    const page = await mountSavePage(mode)
    const config = { ...INSTANCE.config, max_concurrency: Number.MAX_SAFE_INTEGER, max_concurrency_per_credential: 0 }
    await page.setConfig(config)
    await page.form.find('[data-testid="provider-config-submit"]').trigger('click')
    await flushPromises()
    expect(page.warn).not.toHaveBeenCalled()
    if (mode === 'create') {
      expect(page.create).toHaveBeenCalledWith(expect.objectContaining({ config }))
      expect(page.update).not.toHaveBeenCalled()
    }
    else {
      expect(page.update).toHaveBeenCalledWith(INSTANCE.id, expect.objectContaining({ config }))
      expect(page.create).not.toHaveBeenCalled()
    }
    page.wrapper.unmount()
  })
})
