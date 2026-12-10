import { describe, expect, it } from 'vitest'
import { buildConditionParams, isSetField } from '@/lib/domain/marketingCondition'
import type { MarketingDriverManifestDto, MarketingFieldDto } from '@/api'

const field = (over: Partial<MarketingFieldDto>): MarketingFieldDto => ({
  key: '',
  label_key: 'marketing.field.x',
  input: 'text',
  options: null,
  values: null,
  required: true,
  numeric: false,
  min: null,
  max: null,
  default_int: null,
  default_bool: null,
  ...over,
})

const driver = (kind: string, fields: MarketingFieldDto[]): MarketingDriverManifestDto => ({
  kind,
  label_key: `marketing.driver.${kind}`,
  fields,
})

describe('marketing condition payload contract', () => {
  it('keeps scalar text fields scalar (GitHub Star)', () => {
    const d = driver('github_star', [field({ key: 'repo' })])
    expect(isSetField(d.fields[0]!)).toBe(false)
    expect(buildConditionParams(d, { repo: 'lioisme/hermes-router' }, {
      repo: ['stale/array'],
    })).toEqual({ repo: 'lioisme/hermes-router' })
  })

  it('keeps select/integer fields scalar', () => {
    const d = driver('provider_bound', [field({ key: 'provider', input: 'select', options: 'providers' })])
    expect(buildConditionParams(d, { provider: 'github' }, {})).toEqual({ provider: 'github' })

    const t = driver('token_usage', [
      field({ key: 'tokens', input: 'integer', default_int: 1000 }),
      field({ key: 'model_id', input: 'select', options: 'models', numeric: true, required: false }),
    ])
    expect(buildConditionParams(t, { tokens: 5000, model_id: '7' }, {})).toEqual({
      tokens: 5000,
      model_id: 7,
    })
  })

  it('only multi_select becomes an array (invite providers)', () => {
    const d = driver('invite_count', [
      field({ key: 'count', input: 'integer', default_int: 1 }),
      field({ key: 'providers', input: 'multi_select', options: 'providers', required: false }),
    ])
    expect(isSetField(d.fields[1]!)).toBe(true)
    expect(buildConditionParams(d, { count: 2 }, { providers: ['github', 'google'] })).toEqual({
      count: 2,
      providers: ['github', 'google'],
    })
  })
})
