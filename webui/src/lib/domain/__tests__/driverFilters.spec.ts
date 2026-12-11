import { describe, expect, it } from 'vitest'
import { filterDrivers } from '../driverFilters'
import type { ProviderDriver } from '@/api'

function d(p: Partial<ProviderDriver>): ProviderDriver {
  return {
    name: 'custom', display_name: 'Custom', description: '', protocols: [],
    credential_acquisition: [], account_kinds: [], form_schema: [], credential_schema: [],
    ...p,
  }
}

describe('filterDrivers', () => {
  const list = [
    d({ name: 'agnes', display_name: 'Agnes AI', driver_type: 'openapi', tags: ['open'] }),
    d({ name: 'webmail-gw', display_name: 'Web Mail', driver_type: 'web', tags: ['private'] }),
    d({ name: 'agentmail-gw', display_name: 'Agent', driver_type: 'agent', tags: ['private', 'anonymous'] }),
  ]
  it('按类型筛选', () => {
    expect(filterDrivers(list, { type: 'web' }).map(x => x.name)).toEqual(['webmail-gw'])
    expect(filterDrivers(list, { type: 'agent' }).map(x => x.name)).toEqual(['agentmail-gw'])
    expect(filterDrivers(list, { type: 'openapi' }).map(x => x.name)).toEqual(['agnes'])
  })
  it('按标签筛选', () => {
    expect(filterDrivers(list, { tag: 'private' }).map(x => x.name)).toEqual(['webmail-gw', 'agentmail-gw'])
    expect(filterDrivers(list, { tag: 'open' }).map(x => x.name)).toEqual(['agnes'])
  })
  it('按全文筛选', () => {
    expect(filterDrivers(list, { q: 'agentmail' }).map(x => x.name)).toEqual(['agentmail-gw'])
    expect(filterDrivers(list, { q: '' }).length).toBe(3)
  })
})
