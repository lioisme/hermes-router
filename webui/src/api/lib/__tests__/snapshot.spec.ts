import { describe, expect, it } from 'vitest'
import { mergeToggleSnapshot, normalizeRowBools, toBool } from '../snapshot'
import { boolRow, boolRows } from '../request'

/**
 * NEXUS_V1 D1:写响应快照工具契约。
 * 根因:updateRoute 等接口返回 `{ route: dto }`,前端把整个 body 当 DTO
 * 时 toBool(undefined)→false 会污染受控 Switch(须手动刷新)。
 * TY-03 起「在候选键里猜信封」的助手已删除 —— 键名由 `*Envelope`
 * 类型与后端契约钉死,此处只测剩下的布尔轨与合并原语。
 */

describe('toBool (NEXUS_V1 D1)', () => {
  it('treats null/undefined as false and 1 as true', () => {
    expect(toBool(undefined)).toBe(false)
    expect(toBool(null)).toBe(false)
    expect(toBool(0)).toBe(false)
    expect(toBool(1)).toBe(true)
    expect(toBool(true)).toBe(true)
    expect(toBool(false)).toBe(false)
  })
})

describe('boolRow / boolRows (TY-03 同轨)', () => {
  it('单行与多行走同一实现:整数位归一为布尔、无该键即不发明', () => {
    expect(boolRow({ id: 9, is_active: 1 })).toEqual({ id: 9, is_active: true })
    expect(boolRow({ id: 3, is_enabled: 0 })).toEqual({ id: 3, is_enabled: false })
    expect(boolRow({ id: 1 })).toEqual({ id: 1 })
    expect(boolRows([{ id: 1, is_active: 1 }])).toEqual([{ id: 1, is_active: true }])
  })
})

describe('mergeToggleSnapshot', () => {
  it('request intent wins for switch field after 2xx; server fields otherwise', () => {
    const row = { id: 1, is_active: false, channel_slug: 'acme', vendor_model_id: 'm' }
    const server = { id: 1, is_active: false as boolean, weight: 3 }
    const next = mergeToggleSnapshot(row, 'is_active', true, server)
    expect(next.is_active).toBe(true)
    expect(next.channel_slug).toBe('acme')
    expect((next as { weight?: number }).weight).toBe(3)
  })
})

describe('normalizeRowBools', () => {
  it('maps list rows is_active/is_enabled', () => {
    const rows = normalizeRowBools([
      { id: 1, is_active: 1 },
      { id: 2, is_enabled: 0 },
      { id: 3, name: 'x' },
    ])
    expect(rows[0]?.is_active).toBe(true)
    expect(rows[1]?.is_enabled).toBe(false)
    expect(rows[2]).toEqual({ id: 3, name: 'x' })
  })
})
