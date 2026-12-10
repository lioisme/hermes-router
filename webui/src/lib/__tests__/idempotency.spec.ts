import { afterEach, describe, expect, it, vi } from 'vitest'
import { newIdempotencyKey } from '@/lib/idempotency'

const UUID_V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i

/**
 * AMERICIUM_V1 D9(第九十二次业主令⑧):`crypto.randomUUID` 只在安全上下文可用。
 * 明文 HTTP 下必须走 `getRandomValues` 兜底,且恒为 UUID v4 形态。
 */
describe('newIdempotencyKey (AMERICIUM D9 令⑧)', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('安全上下文优先 randomUUID(透传)', () => {
    const randomUUID = vi.fn(() => '11111111-1111-4111-8111-111111111111')
    vi.stubGlobal('crypto', { randomUUID, getRandomValues: vi.fn() })
    expect(newIdempotencyKey()).toBe('11111111-1111-4111-8111-111111111111')
    expect(randomUUID).toHaveBeenCalledTimes(1)
  })

  it('randomUUID 缺失(明文 HTTP)⇒ getRandomValues 生成 v4', () => {
    vi.stubGlobal('crypto', {
      getRandomValues: (arr: Uint8Array) => {
        arr.fill(7)
        return arr
      },
    })
    const key = newIdempotencyKey()
    expect(key).toMatch(UUID_V4)
    expect(key).toBe('07070707-0707-4707-8707-070707070707')
  })

  it('randomUUID 抛错 ⇒ 同样回落 v4', () => {
    vi.stubGlobal('crypto', {
      randomUUID: () => { throw new Error('not allowed') },
      getRandomValues: (arr: Uint8Array) => {
        arr.fill(1)
        return arr
      },
    })
    expect(newIdempotencyKey()).toMatch(UUID_V4)
  })

  it('crypto 完全缺失 ⇒ Math.random 兜底仍为 v4', () => {
    vi.stubGlobal('crypto', undefined)
    const spy = vi.spyOn(Math, 'random').mockReturnValue(0.5)
    expect(newIdempotencyKey()).toMatch(UUID_V4)
    spy.mockRestore()
  })

  it('1000 次无重复', () => {
    let seq = 0
    vi.stubGlobal('crypto', {
      getRandomValues: (arr: Uint8Array) => {
        const n = seq++
        arr[0] = n & 0xff
        arr[1] = (n >> 8) & 0xff
        arr[2] = (n >> 16) & 0xff
        arr[3] = (n >> 24) & 0xff
        for (let i = 4; i < arr.length; i++) arr[i] = i
        return arr
      },
    })
    const keys = new Set(Array.from({ length: 1000 }, () => newIdempotencyKey()))
    expect(keys.size).toBe(1000)
  })
})

/**
 * 源码扫描:业务面禁直接 `crypto.randomUUID`(唯一允许位 = `lib/idempotency.ts`)。
 * 负控 = 在任意业务文件写回 `crypto.randomUUID` ⇒ 本用例红。
 */
const SOURCES = Object.entries(import.meta.glob<string>(
  ['../../{api,components,composables,lib,oauth,pages,stores}/**/*.{ts,vue}', '../../main.ts'],
  { query: '?raw', import: 'default', eager: true },
)).filter(([file]) => !file.includes('__tests__') && !file.endsWith('.spec.ts'))

describe('crypto.randomUUID 单源 (AMERICIUM D9 令⑧)', () => {
  it('仅 lib/idempotency.ts 可出现', () => {
    const offenders = SOURCES
      .filter(([file]) => !file.endsWith('idempotency.ts'))
      .filter(([, code]) => /crypto\.randomUUID/.test(code))
      .map(([file]) => file)
    expect(offenders, `禁止直接调用 crypto.randomUUID:${offenders.join(', ')}`).toEqual([])
  })
})
