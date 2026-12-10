import { describe, expect, it } from 'vitest'
import { INVITE_KEY, INVITE_QUERY_KEY, inviteCodeOf, inviteLinkOf } from '@/lib/domain/invite'

/**
 * VELUM_V1 D10(业主要求⑥)+ VANADIUM_V1 D5(第二十一次后令④):
 * 邀请链接的**拼装与读取同一单源**,且形态 = 纯路径 `/invite/<码>`。
 * 判据 = round-trip:builder 产出 → 路由 params 解回 reader,码恒等。
 */
describe('invite link single source (VELUM_V1 D10 / VANADIUM_V1 D5)', () => {
  it('round-trips builder → params reader for every shareable code shape', () => {
    for (const code of ['ABCDEFGH23456789JKLM', 'X234-5678-9AB0-CD1E', '0123456789']) {
      const url = new URL(inviteLinkOf(code, 'https://gw.example.com'))
      expect(url.search, '链接形态零查询串').toBe('')
      expect(url.pathname).toBe(`/invite/${encodeURIComponent(code)}`)
      // vue-router 交出的 params 已解码 ⇒ 读取侧吃的就是解码串
      expect(inviteCodeOf({ invite: decodeURIComponent(url.pathname.split('/').pop() ?? '') }))
        .toBe(code)
    }
  })

  it('拼装键与读取键同名 ⇒ 键名漂移不可达', () => {
    expect(INVITE_KEY).toBe('invite')
    expect(INVITE_QUERY_KEY, '历史别名同值(守卫搬运票据仍吃这一名)').toBe(INVITE_KEY)
    expect(inviteLinkOf('X2345678', 'https://h')).toBe('https://h/invite/X2345678')
  })

  it('reader fails soft on non-string / missing values', () => {
    expect(inviteCodeOf({})).toBe('')
    expect(inviteCodeOf({ [INVITE_KEY]: 42 })).toBe('')
    expect(inviteCodeOf({ [INVITE_KEY]: '  X234  ' })).toBe('X234')
  })
})
