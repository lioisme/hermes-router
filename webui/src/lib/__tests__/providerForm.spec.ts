import { describe, expect, it } from 'vitest'
import type { ProviderDriver, ProviderInstance } from '@/api'
import { formStateFromInstance, initialFormState, PROVIDER_CAPACITY_KEYS, setProviderCapacity, toCreateBody, toUpdateBody, toggleProtocol, validProviderCapacity } from '@/lib/providerForm'

/**
 * ACTINIUM_V1 D5:配置表单状态单源单测(任务书 AC-11/AC-23/AC-24)。
 *
 * 判据核心(业主令③「一模一样」+ 令⑤「内置不是硬编码」):
 *  * 新建态初值**只**来自 `driver.defaults`(删掉声明即无值,证明前端零策略字面量);
 *  * 编辑态水合**只**来自服务端实例;
 *  * 两种状态的**形状逐键相等**(同一套表单因此可能);
 *  * 提交体差异仅存在于适配器(创建带 driver_name,更新不带;都不带 `base_url`)。
 */
const DRIVER: ProviderDriver = {
  name: 'opencode',
  display_name: 'OpenCode',
  protocols: ['openai-completions', 'anthropic-messages'],
  credential_acquisition: ['api_key'],
  account_kinds: [],
  credential_schema: [],
  form_schema: [
    {
      key: 'account_kind',
      label: 'Account kind',
      kind: 'select',
      required: true,
      default: 'zen',
      options: [['zen', 'Zen'], ['go', 'Go']],
    },
  ],
  supported_ua_strategies: ['gateway_default', 'passthrough', 'custom'],
  default_ua_strategy: 'gateway_default',
  defaults: {
    display_name: 'OpenCode',
    enabled: false,
    protocols: ['anthropic-messages'],
    endpoints: [
      { url: 'https://zen', protocols: ['anthropic-messages'], enabled: true, preferred: true, account_kind: 'zen' },
      { url: 'https://go', protocols: ['anthropic-messages'], enabled: true, preferred: false, account_kind: 'go' },
    ],
  },
}

const INSTANCE: ProviderInstance = {
  id: 'pi_zen',
  slug: 'opencode-zen',
  display_name: 'My OpenCode',
  driver_name: 'opencode',
  base_url: 'https://zen',
  protocols: ['anthropic-messages'],
  config: { account_kind: 'zen' },
  is_active: true,
  endpoints: [
    { id: 1, base_url: 'https://zen', priority: 100, is_active: true, protocols: ['anthropic-messages'], built_in: true },
    { id: 2, base_url: 'https://mirror', priority: 200, is_active: false, protocols: [], built_in: false },
  ],
}

describe('providerForm(ACTINIUM D5)', () => {
  it('新建态初值 = 声明(名称/启停/勾选/接入点),零字面量', () => {
    const state = initialFormState(DRIVER)
    expect(state.name).toBe('OpenCode')
    expect(state.is_active, '启停默认吃声明(本例 false)').toBe(false)
    expect(state.protocols, '勾选默认吃声明,而不是「全部勾上」').toEqual(['anthropic-messages'])
    expect(state.config).toEqual({ account_kind: 'zen' })
    // 声明的 `account_kind` 缺省值('zen')参与过滤 ⇒ go 腿不进初值
    expect(state.endpoints.map(r => r.base_url)).toEqual(['https://zen'])
    expect(state.endpoints[0]!.built_in).toBe(true)
  })

  it('无声明(纯自定义驱动)⇒ 回落 manifest,不发明默认值', () => {
    const state = initialFormState({ ...DRIVER, defaults: undefined })
    expect(state.name).toBe('')
    expect(state.is_active).toBe(true)
    expect(state.protocols).toEqual(DRIVER.protocols)
    expect(state.endpoints).toEqual([])
  })

  it('编辑态水合 = 服务端实例', () => {
    const state = formStateFromInstance(INSTANCE)
    expect(state.name).toBe('My OpenCode')
    // 令⑥:业务 ID = 实例 slug(创建后不可变)
    expect(state.id).toBe('opencode-zen')
    expect(state.endpoints.map(r => r.base_url)).toEqual(['https://zen', 'https://mirror'])
    expect(state.endpoints[1]!.is_active).toBe(false)
  })

  it('两种状态形状逐键相等(同一套表单的类型级保证)', () => {
    const a = Object.keys(initialFormState(DRIVER)).sort()
    const b = Object.keys(formStateFromInstance(INSTANCE)).sort()
    expect(a).toEqual(b)
    const rowA = Object.keys(initialFormState(DRIVER).endpoints[0]!).sort()
    const rowB = Object.keys(formStateFromInstance(INSTANCE).endpoints[0]!).sort()
    expect(rowA).toEqual(rowB)
  })

  it('提交适配器:创建带 driver_name,更新不带;两者都不再发单值 base_url', () => {
    const state = formStateFromInstance(INSTANCE)
    const create = toCreateBody('opencode', state)
    expect(create.driver_name).toBe('opencode')
    expect(create.id).toBe('opencode-zen')
    expect(create.endpoints).toHaveLength(2)
    expect('base_url' in create).toBe(false)
    const update = toUpdateBody(state)
    expect('driver_name' in update).toBe(false)
    expect('base_url' in update).toBe(false)
    // WO-152 令⑤:更新契约键 = slug(旧形发 id 被服务端 serde 静默丢弃)
    expect(update.slug).toBe('opencode-zen')
    expect('id' in update).toBe(false)
    expect(update.endpoints!.map(e => e.base_url)).toEqual(['https://zen', 'https://mirror'])
  })

  it('容量缺省不造值;只住 config,编辑/创建提交不抹驱动配置', () => {
    const initial = initialFormState(DRIVER)
    expect(PROVIDER_CAPACITY_KEYS.every(key => !(key in initial.config) && !(key in initial))).toBe(true)
    const config = {
      ...INSTANCE.config,
      max_concurrency: 8,
      max_concurrency_per_credential: 2,
      credential_cooldown_secs: 0,
      driver_extra: { keep: true },
    }
    const state = formStateFromInstance({ ...INSTANCE, config })
    expect(state.config).toEqual(config)
    expect(state.config).not.toBe(config)
    expect(PROVIDER_CAPACITY_KEYS.some(key => key in state)).toBe(false)
    expect(toCreateBody(DRIVER.name, state).config).toEqual(config)
    expect(toUpdateBody(state).config).toEqual(config)
  })

  it.each(PROVIDER_CAPACITY_KEYS)('%s:非负安全整数或 undefined;拒绝小数、溢出、非有限与错类型', (key) => {
    for (const value of [undefined, 0, 1, Number.MAX_SAFE_INTEGER]) {
      expect(validProviderCapacity({ [key]: value }), `${key}=${String(value)}`).toBe(true)
    }
    for (const value of [-1, 0.5, Number.MAX_SAFE_INTEGER + 1, NaN, Infinity, -Infinity, '1', '', null, true, [], {}]) {
      expect(validProviderCapacity({ [key]: value }), `${key}=${JSON.stringify(value)}`).toBe(false)
    }
  })

  it.each(PROVIDER_CAPACITY_KEYS)('%s:空值删键;0保留;非法数不舍入或改写', (key) => {
    const config = { ...INSTANCE.config, [key]: 5, driver_extra: true }
    const cleared = setProviderCapacity(config, key, undefined)
    expect(key in cleared).toBe(false)
    expect(cleared).toEqual({ ...INSTANCE.config, driver_extra: true })
    expect(config[key]).toBe(5)
    expect(setProviderCapacity(config, key, 0)[key]).toBe(0)
    expect(setProviderCapacity(config, key, 1.5)[key]).toBe(1.5)
    expect(setProviderCapacity(config, key, -1)[key]).toBe(-1)
  })

  it('传输/UA:缺省校验开 + gateway_default;显式值随水合与提交体往返', () => {
    const base = formStateFromInstance(INSTANCE)
    expect(base.tls_verify).toBe(true)
    expect(base.user_agent_strategy).toBe('gateway_default')
    const state = formStateFromInstance({
      ...INSTANCE,
      tls_verify: false,
      user_agent_strategy: 'custom',
      user_agent: ' MyUA/1 ',
    })
    const create = toCreateBody('custom', state)
    expect(create.tls_verify).toBe(false)
    expect(create.user_agent_strategy).toBe('custom')
    expect(create.user_agent).toBe('MyUA/1')
    const update = toUpdateBody(state)
    expect(update.tls_verify).toBe(false)
    expect(update.user_agent).toBe('MyUA/1')
  })

  it('协议勾选:增删幂等(重复勾选不产生重复项)', () => {
    const state = formStateFromInstance(INSTANCE)
    expect(toggleProtocol(state, 'openai-completions', true)).toEqual(['anthropic-messages', 'openai-completions'])
    expect(toggleProtocol(state, 'openai-completions', true)).toHaveLength(2)
    expect(toggleProtocol(state, 'anthropic-messages', false)).toEqual([])
  })
})
