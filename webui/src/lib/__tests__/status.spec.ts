import { describe, expect, it } from 'vitest'
import { beforeAll } from 'vitest'
import { callStatusBadge, httpStatusBadge, activeBadge, roleBadge } from '../status'
import { setLang } from '../../locales'

beforeAll(() => setLang('zh'))

describe('状态徽章映射（纯函数，无新建组件）', () => {
  it('call_logs.status → success/destructive', () => {
    expect(callStatusBadge('success').label).toBe('成功')
    expect(callStatusBadge('error').variant).toBe('destructive')
    // UNBITRIUM D4:「未知」词面退役 —— 缺失态归「失败」档词。
    expect(callStatusBadge(undefined).label).toBe('失败')
    expect(callStatusBadge(null).class).toContain('text-muted-foreground')
  })

  // BARIUM_V1 D4/TG09(第一百零九次业主令):状态徽标单源矩阵(码+五语文案;
  // TERMS §25 闭集;色档 = 成功 success / 429·5xx destructive / 其余 4xx warning)
  describe('httpStatusBadge(码+文案;禁行背景色替代语义)', () => {
    it('200 成功 = success 档「200 成功」', () => {
      const b = httpStatusBadge(200, 'success')
      expect(b.label).toBe('200 成功')
      expect(b.class).toContain('bg-success/10')
    })
    it('429 = destructive 档(限流)', () => {
      const b = httpStatusBadge(429, 'error')
      expect(b.label).toBe('429 请求过于频繁')
      expect(b.variant).toBe('destructive')
    })
    it('5xx = destructive 档', () => {
      for (const c of [500, 502, 503, 504]) {
        expect(httpStatusBadge(c, 'error').variant, `${c}`).toBe('destructive')
        expect(httpStatusBadge(c, 'error').label, `${c}`).toMatch(new RegExp(`^${c} `))
      }
    })
    it('其余 4xx = warning 档(403/402/401/400/404/408)', () => {
      for (const c of [400, 401, 402, 403, 404, 408]) {
        expect(httpStatusBadge(c, 'error').variant, `${c}`).toBe('secondary')
        expect(httpStatusBadge(c, 'error').class, `${c}`).toContain('bg-warning/10')
      }
      expect(httpStatusBadge(403, 'error').label).toBe('403 无权限')
      expect(httpStatusBadge(402, 'error').label).toBe('402 余额不足')
    })
    it('边界判例(Q-3):200 + error = 「200·中断」destructive(不冒充成功,不伪造 5xx)', () => {
      const b = httpStatusBadge(200, 'error')
      expect(b.label).toBe('200 · 中断')
      expect(b.variant).toBe('destructive')
    })
    it('码缺失(null) = muted「失败」词面(UNBITRIUM D4:未知词面退役;迁移 157 回填后仅存量残行)', () => {
      const b = httpStatusBadge(null, 'error')
      expect(b.label).toBe('失败')
      expect(b.class).toContain('text-muted-foreground')
    })
    it('合法未知码按类别展示，2xx不能全按200处理', () => {
      for (const code of [201, 202, 204, 206, 299]) {
        expect(httpStatusBadge(code, 'success').class).toContain('bg-success/10')
        expect(httpStatusBadge(code, 'error').variant).toBe('destructive')
      }
      expect(httpStatusBadge(103, null).class).toContain('bg-info/10')
      expect(httpStatusBadge(307, 'error').class).toContain('bg-info/10')
      expect(httpStatusBadge(200, null).class).toContain('text-muted-foreground')
      for (const code of [99, 600, 200.5, Number.NaN]) {
        expect(httpStatusBadge(code, 'success').label).toBe('失败')
      }
    })
    it('越出闭集的码走通用「失败」档词(理论不可达;写点单源)', () => {
      expect(httpStatusBadge(418, 'error').label).toBe('418 失败')
      expect(httpStatusBadge(418, 'error').variant).toBe('secondary')
    })
  })

  it('activeBadge: 0/1 已归一为 boolean', () => {
    expect(activeBadge(true).label).toBe('已启用')
    expect(activeBadge(false).label).toBe('已停用')
  })

  it('roleBadge', () => {
    expect(roleBadge(true).label).toBe('管理员')
    expect(roleBadge(false).label).toBe('普通用户')
  })
})
