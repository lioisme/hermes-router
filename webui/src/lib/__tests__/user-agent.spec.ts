import { describe, expect, it } from 'vitest'
import { isFullUserAgent } from '@/lib/domain/userAgent'

/** FORGE_V1 D3:完整 UA 形态判定(与后端 is_full_user_agent 同式) */
describe('isFullUserAgent', () => {
  it('accepts complete user-agent strings', () => {
    expect(isFullUserAgent('opencode/1.18.31')).toBe(true)
    expect(isFullUserAgent('test-runner/1.0')).toBe(true)
    expect(isFullUserAgent(
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/126.0 Safari/537.36',
    )).toBe(true)
    expect(isFullUserAgent('  hermes-router/1.2.3  ')).toBe(true)
  })

  it('rejects simple tokens, empty and malformed values', () => {
    expect(isFullUserAgent('')).toBe(false)
    expect(isFullUserAgent('   ')).toBe(false)
    expect(isFullUserAgent('no-slash-token')).toBe(false)
    expect(isFullUserAgent('/leading')).toBe(false)
    expect(isFullUserAgent('trailing/')).toBe(false)
    expect(isFullUserAgent('bad\nua/1.0')).toBe(false)
    expect(isFullUserAgent('x'.repeat(257))).toBe(false)
  })
})
