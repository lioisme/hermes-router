import { beforeEach, describe, expect, it } from 'vitest'
import axios from 'axios'
import {
  diagnosticsDump,
  recentFailures,
  recordFailure,
  setDiagnosticsRouteReader,
} from '@/lib/diagnostics'
import { normalizeError } from '@/api'

/**
 * STACK_V1 QG-04:「错误可归因」那两腿的判据(上报腿按 §7 零遥测条刻意不做)。
 *
 * 环是有界的、字段是要单行的、`x-request-id` 必须真的从响应头走到现场里 ——
 * 这三件事都是「运维方拿到一条 JSON 能不能定位」的实际承重点。
 */

beforeEach(() => {
  setDiagnosticsRouteReader(() => '/console/usage?user_id=7')
})

describe('诊断环 (QG-04)', () => {
  it('有界:超出即丢最旧,现场按新→旧排', () => {
    for (let i = 0; i < 25; i++) {
      recordFailure({ kind: 'vue', error: new Error(`boom-${i}`) })
    }
    const list = recentFailures()
    expect(list.length).toBeLessThanOrEqual(20)
    expect(list[0]?.message).toBe('boom-24')
    expect(list.some(r => r.message === 'boom-0'), '最旧一条应被挤出').toBe(false)
  })

  it('换行被压平且超长截断:一条 JSON 必须可贴进工单', () => {
    recordFailure({
      kind: 'rejection',
      error: new Error(`第一行\n第二行   ${'x'.repeat(600)}`),
    })
    const last = recentFailures()[0]!
    expect(last.message).not.toContain('\n')
    expect(last.message.length).toBeLessThanOrEqual(401)
    expect(last.route).toBe('/console/usage?user_id=7')
  })

  it('接口失败在归一点留现场,并带 x-request-id 与稳定码', () => {
    const err = new axios.AxiosError(
      'Request failed: conflict',
      'ERR_BAD_REQUEST',
      { url: '/admin/channels/1' } as never,
      {},
      {
        status: 409,
        data: { error: { message: 'slug taken', code: 'channel_slug_conflict' } },
        headers: { 'x-request-id': 'req-abc-123' },
      } as never,
    )
    const api = normalizeError(err)
    expect(api.requestId).toBe('req-abc-123')
    const last = recentFailures()[0]!
    expect(last.kind).toBe('api')
    expect(last.requestId).toBe('req-abc-123')
    expect(last.code).toBe('channel_slug_conflict')
  })

  it('dump 是一条可复制的完整现场(含路由/语种/UA)', () => {
    recordFailure({ kind: 'window', error: new Error('script died') })
    const parsed = JSON.parse(diagnosticsDump({ build: 'ci-1' })) as {
      url: string
      lang: string
      agent: string
      build: string
      failures: Array<{ kind: string }>
    }
    expect(parsed.url).toBe('/console/usage?user_id=7')
    expect(parsed.lang).toBeTruthy()
    expect(parsed.agent).toContain('Mozilla')
    expect(parsed.build).toBe('ci-1')
    expect(parsed.failures[0]?.kind).toBe('window')
  })
})
