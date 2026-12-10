import { describe, expect, it } from 'vitest'
import type { DriverDefaults, ProviderEndpoint } from '@/api'
import {
  draftErrors,
  draftFormError,
  draftsFromDefaults,
  draftsFromEndpoints,
  emptyDraft,
  isAbsoluteHttpUrl,
  moveDraft,
  toEndpointInputs,
} from '@/lib/domain/endpointDraft'

/**
 * ACTINIUM_V1 D6:接入点池纯逻辑单测(任务书 AC-18/AC-22/AC-23)。
 *
 * 为什么纯函数先行:多 BaseURL 的「什么叫重复地址/非法地址/至少一条启用」不能写在
 * 组件里 —— 否则表单与判据各写一遍(本批审计 AX-10/AX-30 的同型病灶)。
 */
const DEFAULTS: DriverDefaults = {
  display_name: 'OpenCode',
  enabled: true,
  protocols: ['openai-completions', 'anthropic-messages'],
  endpoints: [
    { url: 'https://zen/v1', protocols: ['openai-completions'], enabled: true, preferred: true, account_kind: 'zen' },
    { url: 'https://zen', protocols: ['anthropic-messages'], enabled: true, preferred: false, account_kind: 'zen' },
    { url: 'https://go/v1', protocols: ['openai-completions'], enabled: true, preferred: false, account_kind: 'go' },
    { url: 'https://off/v1', protocols: [], enabled: false, preferred: false, account_kind: null },
  ],
}

const ROWS: ProviderEndpoint[] = [
  { id: 1, base_url: 'https://a/v1', priority: 100, is_active: true, protocols: [], built_in: true },
  { id: 2, base_url: 'https://b/v1', priority: 200, is_active: false, protocols: ['openai-completions'], built_in: false },
]

describe('endpointDraft(ACTINIUM D6)', () => {
  it('声明派生:按 account_kind 过滤,序 = 声明序,内置标记与启用态随声明', () => {
    const zen = draftsFromDefaults(DEFAULTS, 'zen')
    expect(zen.map(r => r.base_url)).toEqual(['https://zen/v1', 'https://zen', 'https://off/v1'])
    expect(zen.every(r => r.built_in)).toBe(true)
    expect(zen[0]!.preferred).toBe(true)
    expect(zen.filter(r => r.is_active)).toHaveLength(2)

    const go = draftsFromDefaults(DEFAULTS, 'go')
    expect(go.map(r => r.base_url)).toEqual(['https://go/v1', 'https://off/v1'])
  })

  it('读回水合:序 = 服务端优先级序,内置/启用原样保留', () => {
    const rows = draftsFromEndpoints(ROWS)
    expect(rows.map(r => r.base_url)).toEqual(['https://a/v1', 'https://b/v1'])
    expect(rows[0]!.built_in).toBe(true)
    expect(rows[1]!.is_active).toBe(false)
    expect(rows[1]!.protocols).toEqual(['openai-completions'])
  })

  it('提交映射:剔除空行,空协议不提交(服务端语义 = 不限)', () => {
    const drafts = [...draftsFromEndpoints(ROWS), emptyDraft()]
    const inputs = toEndpointInputs(drafts)
    expect(inputs).toHaveLength(2)
    expect(inputs[0]).toEqual({ base_url: 'https://a/v1', protocols: undefined, is_active: true })
    expect(inputs[1]!.protocols).toEqual(['openai-completions'])
  })

  it('行级校验:非法地址 / 重复地址(尾斜杠与大小写归一后比较)', () => {
    expect(isAbsoluteHttpUrl('https://a/v1')).toBe(true)
    expect(isAbsoluteHttpUrl('ftp://a')).toBe(false)
    expect(isAbsoluteHttpUrl('a/v1')).toBe(false)
    const dup = draftsFromDefaults(DEFAULTS, 'zen')
    const clash = dup.map((r, i) => (i === 0 ? { ...r, base_url: 'https://zen/' } : r))
    const errs = draftErrors(clash)
    expect(errs[0]).toBe('dup')
    expect(errs[1]).toBe('dup')
    const bad = [{ ...emptyDraft(), base_url: 'not a url' }]
    expect(draftErrors(bad)[0]).toBe('url')
  })

  it('整表校验:空集与「全停用」都必须拦下(令⑤ 多 BaseURL ≠ 可全停)', () => {
    expect(draftFormError([])).toBe('empty')
    expect(draftFormError([{ ...emptyDraft(), base_url: 'https://a/v1', is_active: false }])).toBe('noActive')
    expect(draftFormError([{ ...emptyDraft(), base_url: 'https://a/v1' }])).toBeNull()
  })

  it('排序:上/下移即数组序(越界返回副本,原数组不变)', () => {
    const rows = draftsFromEndpoints(ROWS)
    const moved = moveDraft(rows, 1, 0)
    expect(moved.map(r => r.base_url)).toEqual(['https://b/v1', 'https://a/v1'])
    expect(rows.map(r => r.base_url)).toEqual(['https://a/v1', 'https://b/v1'])
    expect(moveDraft(rows, 0, -1).map(r => r.base_url)).toEqual(['https://a/v1', 'https://b/v1'])
    expect(moveDraft(rows, 5, 0).map(r => r.base_url)).toEqual(['https://a/v1', 'https://b/v1'])
  })
})
