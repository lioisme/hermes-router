import { describe, expect, it } from 'vitest'
import { migrateStorageNamespace, STORAGE_KEYS } from '../storage'

const legacy = (key: string) => 'token' + 'rust:' + key.split(':').slice(1).join(':')
function store(initial: Record<string, string>, failWrite = false) {
  const values = new Map(Object.entries(initial))
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      if (failWrite)
        throw new Error('quota')
      values.set(key, value)
    },
    removeItem: (key: string) => { values.delete(key) },
  }
}

describe('storage namespace migration', () => {
  it('moves auth and preferences once without losing values', () => {
    const target = store({ [legacy(STORAGE_KEYS.access)]: 'jwt', [legacy(STORAGE_KEYS.theme)]: 'dark' })
    migrateStorageNamespace(Object.values(STORAGE_KEYS), target)
    expect(target.getItem(STORAGE_KEYS.access)).toBe('jwt')
    expect(target.getItem(STORAGE_KEYS.theme)).toBe('dark')
    expect(target.getItem(legacy(STORAGE_KEYS.access))).toBeNull()
    migrateStorageNamespace(Object.values(STORAGE_KEYS), target)
    expect(target.getItem(STORAGE_KEYS.access)).toBe('jwt')
  })

  it('keeps newer credentials and removes stale legacy credentials', () => {
    const target = store({ [STORAGE_KEYS.refresh]: 'new', [legacy(STORAGE_KEYS.refresh)]: 'old' })
    migrateStorageNamespace(Object.values(STORAGE_KEYS), target)
    expect(target.getItem(STORAGE_KEYS.refresh)).toBe('new')
    expect(target.getItem(legacy(STORAGE_KEYS.refresh))).toBeNull()
  })

  it('retains the only copy if writing the new key fails', () => {
    const target = store({ [legacy(STORAGE_KEYS.ui)]: '{"pageSize":50}' }, true)
    expect(() => migrateStorageNamespace(Object.values(STORAGE_KEYS), target)).not.toThrow()
    expect(target.getItem(legacy(STORAGE_KEYS.ui))).toBe('{"pageSize":50}')
    expect(target.getItem(STORAGE_KEYS.ui)).toBeNull()
  })
})
