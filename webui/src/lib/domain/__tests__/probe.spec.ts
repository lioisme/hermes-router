/**
 * PALLADIUM_V1 D2(业主要求②)· 线路测速探针判据。
 *
 * 本 spec 的存在本身就是修复的一部分:CAESIUM_V1 把探针链整块删除时连带删了它的 spec
 * (`历史任务书` §0 台账),于是 RHODIUM 恢复链路后**零判据**盯着地址形状,
 * `/api/v1/health` 这个恒 404 的拼法得以存活整个 OSMIUM 周期。此处按本仓纪律钉三件事:
 * ① 地址形状(把 Base URL 当 origin 用 = 业主所见「服务可达却报失败」的字面根因);
 * ② 跨源不透明响应**不得**判失败(旧形态拿 `ok === false` 当失败 = 假阴性);
 * ③ 两类失败事实(`unreachable` / `bad_response`)不得压成一句吐司(PA-G11);
 * ④ TITANIUM_V1 D5b/V109:**单一速度指标 = 总耗时**,两档措辞(首字节 / 可达)不可达。
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { healthUrlOf, probeFailureOf, probeLine, probeToneOf, PROBE_TIERS, PROBE_TONE_CLASS } from '../probe'

type FetchInit = { mode?: string; cache?: string; method?: string }

function stubFetch(response: { ok: boolean; status: number }, seen: FetchInit[], reject?: Error): void {
  vi.stubGlobal('fetch', vi.fn((url: string, init: FetchInit) => {
    seen.push(init)
    if (reject) return Promise.reject(reject)
    void url
    return Promise.resolve(response)
  }))
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('healthUrlOf —— 健康腿恒挂 origin 根', () => {
  it('网关 Base URL 的 `/v1` 目录段绝不进路径(旧拼法在此恒 404)', () => {
    expect(healthUrlOf('https://gw.example.com/v1')).toBe('https://gw.example.com/health')
    // 负控自证:被删掉的那段仍留在返回值里即为原缺陷形状
    expect(healthUrlOf('https://gw.example.com/v1')).not.toContain('/v1')
  })

  it('origin 入参(带/不带尾斜杠)同形', () => {
    expect(healthUrlOf('http://localhost:8080')).toBe('http://localhost:8080/health')
    expect(healthUrlOf('http://localhost:8080/')).toBe('http://localhost:8080/health')
  })
})

describe('probeLine —— 同源/异源分流', () => {
  it('异源线路走 no-cors:不透明响应(ok=false / status=0)判通了,报总耗时', async () => {
    const seen: FetchInit[] = []
    stubFetch({ ok: false, status: 0 }, seen)
    const r = await probeLine('https://other.example.com/v1')
    expect(seen[0]?.mode).toBe('no-cors')
    expect(seen[0]?.cache).toBe('no-store')
    expect(typeof r.totalMs).toBe('number')
    // V109 单源:出参**只有** totalMs 一枚度量(第二指标整链退役 ⇒ 界面无从二选一)
    expect(Object.keys(r)).toEqual(['totalMs'])
  })

  it('同源走 cors(状态可读)却仍只报总耗时 —— 两档措辞不可达', async () => {
    const sameBase = `${window.location.origin}/v1`
    const seen: FetchInit[] = []
    stubFetch({ ok: true, status: 200 }, seen)
    const r = await probeLine(sameBase)
    expect(seen[0]?.mode).toBe('cors')
    expect(Object.keys(r)).toEqual(['totalMs'])
  })

  it('同源非 2xx = bad_response(与「不可达」两种事实各归一类)', async () => {
    const sameBase = `${window.location.origin}/v1`
    stubFetch({ ok: false, status: 503 }, [])
    let failure: string | null = null
    try {
      await probeLine(sameBase)
    }
    catch (err) {
      failure = probeFailureOf(err)
    }
    expect(failure).toBe('bad_response')
  })

  it('网络层 reject = unreachable(禁与「同源非 2xx」合并呈现)', async () => {
    stubFetch({ ok: true, status: 200 }, [], new TypeError('Failed to fetch'))
    let failure: string | null = null
    try {
      await probeLine('https://down.example.com/v1')
    }
    catch (err) {
      failure = probeFailureOf(err)
    }
    expect(failure).toBe('unreachable')
  })
})

// RUTHENIUM_V1 D2/V89:分档阈值与色映射单源本件。负控 = 改 PROBE_TIERS 任一档线 ⇒ 对应例红。
describe('probeToneOf 三态三色(单一速度轨分档 × 连通性)', () => {
  it('总耗时档:两道线各切一次,零第二档', () => {
    expect(probeToneOf({ totalMs: 10 })).toBe('success')
    expect(probeToneOf({ totalMs: PROBE_TIERS[0] })).toBe('success')
    expect(probeToneOf({ totalMs: PROBE_TIERS[0] + 1 })).toBe('warning')
    expect(probeToneOf({ totalMs: PROBE_TIERS[1] })).toBe('warning')
    expect(probeToneOf({ totalMs: PROBE_TIERS[1] + 1 })).toBe('destructive')
  })

  it('失败态恒 destructive;色映射只出语义 token(AURORA D7)', () => {
    expect(probeToneOf('unreachable')).toBe('destructive')
    expect(probeToneOf('bad_response')).toBe('destructive')
    expect(PROBE_TONE_CLASS.success).toBe('text-success-foreground')
    expect(PROBE_TONE_CLASS.warning).toBe('text-warning-foreground')
    expect(PROBE_TONE_CLASS.destructive).toBe('text-destructive')
  })
})
