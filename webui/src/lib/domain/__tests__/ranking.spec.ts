import { describe, expect, it, vi } from 'vitest'
import {
  boardParts,
  boardRows,
  boardScaleFor,
  rankModeOf,
  compactBucketLabel,
  pctOf,
  rankRows,
  rankRowsWithTail,
  othersLabelOf,
  rankIconKeyOf,
  REST_KEY,
  seriesColorsOf,
  hasTailOf,
} from '../ranking'
import { percentScale } from '../../chart'
import { brandAssetColor } from '../../brandAssets'
import { deriveColorOf } from '../../deriveColor'
import type { AnalyticsRankBoard } from '@/api'

/**
 * TECHNETIUM_V1 D3 立面 + YTTRIUM_V1 D3 重构 + XENON_V1 D2 语义分维:
 * 排行榜映射纯函数契约。锁的是「映射不重排、换算单点、标签/图标投影、轴标
 * 紧凑化、**值轴语义分维**」五件事:
 *  1. 行序 = 服务端 rank 序(禁本地排序;V223);
 *  2. 份额轨 0..1 → 0..100 唯一换算点(全仓唯一 ×100,V224);绝对轨零换算(V252);
 *  3. 厂商维 = 服务端目录权威名直出(YTTRIUM_V1 D2/V226 扩面;`other`/`unknown`
 *     哨兵键由本层 i18n 投影)、客户端维 = 注册表 display_name 服务端直出
 *     (OPAL_V1 D11,哨兵键回落 i18n)、模型维服务端名;图标键 = 闭集键 = lobe 池基名;
 *  4. 轴标紧凑化 = 唯一折算点(R-08:两套时间词表并存);
 *  5. **模型榜 = 绝对量 / 厂商·客户端榜 = 逐桶 100% 份额**(XENON D2/V251,
 *     业主第四十次后令②⑨;维 → 语义单源 `rankModeOf`)。
 */
vi.mock('@/locales', async importOriginal => {
  const original = await importOriginal<typeof import('@/locales')>()
  return { ...original, t: (k: string) => k, hasMsg: () => true }
})

vi.mock('@/lib/domain/clientName', () => ({
  clientLabelOf: (k: string | null) => (k === 'zcode' ? 'ZCode' : '其他客户端'),
}))

const seg = (key: string, name: string, share: number, calls = 0) => ({
  name,
  key,
  calls,
  total_tokens: calls * 11,
  bucket_share: share,
})

function board(dim: AnalyticsRankBoard['dim']): AnalyticsRankBoard {
  return {
    dim,
    total_calls: 100,
    total_tokens: 1100,
    rank: [
      { name: 'alpha', key: 'alpha', calls: 60, total_tokens: 660, share: 0.6 },
      { name: 'beta', key: 'beta', calls: 30, total_tokens: 330, share: 0.3 },
    ],
    rest: { calls: 10, total_tokens: 110, share: 0.1 },
    buckets: [
      {
        label: '2026-10-01',
        empty: false,
        total_calls: 100,
        total_tokens: 1100,
        segments: [seg('alpha', 'alpha', 0.5, 50), seg('beta', 'beta', 0.4, 40)],
        rest: { calls: 10, total_tokens: 110, bucket_share: 0.1 },
      },
      // 补零桶:无调用 = 全零行(形状恒定);SILICON_V1 D3:`empty` 服务端直出
      {
        label: '2026-10-02',
        empty: true,
        total_calls: 0,
        total_tokens: 0,
        segments: [seg('alpha', 'alpha', 0), seg('beta', 'beta', 0)],
        rest: { calls: 0, total_tokens: 0, bucket_share: 0 },
      },
    ],
  }
}

describe('pctOf = 0..1 → 0..100 唯一换算点(V224)', () => {
  it('恒等映射与越界钳制', () => {
    expect(pctOf(0.42)).toBe(42)
    expect(pctOf(0)).toBe(0)
    expect(pctOf(1)).toBe(100)
    expect(pctOf(1.2)).toBe(100)
    expect(pctOf(-0.1)).toBe(0)
  })
})

describe('rankModeOf = 维 → 值轴语义单源(XENON D2/V251)', () => {
  it('模型榜 = 绝对量;厂商/客户端榜 = 逐桶 100% 份额', () => {
    expect(rankModeOf('model')).toBe('absolute')
    expect(rankModeOf('model_vendor')).toBe('share')
    expect(rankModeOf('client')).toBe('share')
  })
})

describe('SILICON D3/V275 份额维恒满高', () => {
  it('有数据桶 Σ(段 + 其余) ≡ 100;零量桶标记由服务端直出', () => {
    const { rows, empties, mode } = boardParts(board('model_vendor'))
    expect(mode, '厂商维 = 份额语义').toBe('share')
    const sum = rows[0]!.values.reduce((a, b) => a + b, 0)
    expect(Math.abs(sum - 100), `份额维每桶恒 100(实得 ${sum})`).toBeLessThan(0.01)
    // 零量桶:标记服务端直出(前端零自算 —— 禁由 Σ 段 == 0 反推)
    expect(empties).toEqual([false, true])
    expect(rows[1]!.values.every(v => v === 0), '零量桶份额全 0(服务端)').toBe(true)
  })

  it('绝对量维不吃零量桶标记(0 高柱是正确读数)', () => {
    const { mode, empties } = boardParts(board('model'), 'day', 'tokens')
    expect(mode).toBe('absolute')
    expect(empties, '标记仍透传(呈现层按维决定用不用)').toEqual([false, true])
  })
})

describe('boardRows = 桶 → 柱行(映射不重排,V223)', () => {
  it('行序 = 桶序;段序 = rank 序 + 其余末位;零值桶恒形状', () => {
    const { rows, seriesNames } = boardRows(board('model_vendor'))
    expect(rows.map(r => r.label)).toEqual(['10/1', '10/2'])
    expect(rows[0]!.values).toEqual([50, 40, 10])
    expect(rows[1]!.values).toEqual([0, 0, 0])
    expect(seriesNames).toEqual(['alpha', 'beta'])
  })
  it('hour 轴标折算 = 紧凑词表(R-08:轴标两套词表并存根除)', () => {
    const b = board('model_vendor')
    b.buckets = [
      {
        label: '03-05 09:00',
        empty: false,
        total_calls: 3,
        total_tokens: 33,
        segments: [seg('alpha', 'alpha', 1, 3)],
        rest: { calls: 0, total_tokens: 0, bucket_share: 0 },
      },
    ]
    const { rows } = boardRows(b, 'hour')
    expect(rows[0]!.label).toBe('09:00')
  })
})

describe('值轴语义分维(XENON D2:绝对量 vs 逐桶份额)', () => {
  it('份额维:值 = bucket_share × 100(服务端分母直出,前端零自算)', () => {
    const { rows, mode } = boardRows(board('model_vendor'))
    expect(mode).toBe('share')
    // 桶 0:alpha 50% / beta 40% / 其余 10% ⇒ 满 100(**每柱等高等价**)
    expect(rows[0]!.values).toEqual([50, 40, 10])
    expect(rows[0]!.values.reduce((a, b) => a + b, 0)).toBe(100)
  })
  it('绝对维(模型榜):值 = 该口径原值,零换算、零差值', () => {
    const calls = boardRows(board('model'), 'day', 'calls')
    expect(calls.mode).toBe('absolute')
    expect(calls.rows[0]!.values).toEqual([50, 40, 10])
    const tokens = boardRows(board('model'), 'day', 'tokens')
    // 550 / 440 / 110(tokens = calls × 11;两枚原值恒并出 ⇒ 前端只选不乘)
    expect(tokens.rows[0]!.values).toEqual([550, 440, 110])
    // 其余段的绝对值吃服务端 rest 原值,不是「全量 − 榜行合计」的差
    expect(tokens.rows[0]!.values[2]).toBe(board('model').buckets[0]!.rest.total_tokens)
  })
  it('域:份额维 = 百分比钉域;绝对维 = 峰值自适应(禁写死上限)', () => {
    const shareRows = boardRows(board('client'))
    expect(boardScaleFor('client', shareRows.rows)).toEqual(percentScale())
    const absRows = boardRows(board('model'), 'day', 'tokens')
    const scale = boardScaleFor('model', absRows.rows)
    expect(scale.domain[0]).toBe(0)
    expect(scale.domain[1]).toBeGreaterThanOrEqual(1100)
    expect(scale.domain[1]).toBeLessThan(2200)
  })
})

describe('compactBucketLabel = 服务端权威桶标 → 轴紧凑词表(唯一折算点)', () => {
  it('hour → HH:mm;day/week → M/D;month 原样;不合形原样(不猜)', () => {
    expect(compactBucketLabel('03-05 09:00', 'hour')).toBe('09:00')
    expect(compactBucketLabel('2026-03-05', 'day')).toBe('3/5')
    expect(compactBucketLabel('2026-03-05', 'week')).toBe('3/5')
    expect(compactBucketLabel('2026-03', 'month')).toBe('2026-03')
    expect(compactBucketLabel('weird', 'day')).toBe('weird')
  })
})

describe('rankRows = 等值文本轨(V228′:sr-only 表承载;标签投影单源,V226)', () => {
  it('厂商维:name = 服务端目录权威名直出(不落技术名)', () => {
    const rows = rankRows(board('model_vendor'))
    expect(rows.map(r => r.label)).toEqual(['alpha', 'beta'])
  })
  it('NICKEL D2:哨兵投影整链退役 —— 行名 = 服务端权威名(零 i18n 二次投影)', () => {
    // 后端两维同规归并 + 前五过滤剔哨兵 ⇒ `rank` 里不存在哨兵键;
    // 本层即便收到(异常夹具)也**原样**透出服务端名,不再有第二套界面词。
    const b = board('model_vendor')
    b.rank = [{ name: 'Acme Labs', key: 'acme', calls: 2, total_tokens: 22, share: 1 }]
    expect(rankRows(b)[0]?.label).toBe('Acme Labs')
    expect(othersLabelOf()).toBe('ranking.others')
  })

  it('NICKEL D2(V333):rankRowsWithTail = 名次行 + 唯一尾段行(值取服务端 rest)', () => {
    const b = board('model_vendor')
    const rows = rankRowsWithTail(b, othersLabelOf())
    expect(rows.length, '行数 == 图面段数(前五 + 其它)').toBe(b.rank.length + 1)
    const tail = rows[rows.length - 1]!
    expect(tail.key).toBe(REST_KEY)
    expect(tail.label).toBe('ranking.others')
    expect(tail.calls).toBe(b.rest.calls)
    expect(tail.tokens).toBe(b.rest.total_tokens)
    expect(tail.share).toBe(b.rest.share)
    expect(tail.iconKey, '尾段不是品牌 ⇒ 不渲染图标').toBeUndefined()
  })

  // STRONTIUM_V1 D2(业主令④):前五 + 其它,两三枚有量组不硬凑五 ——
  // 行数恒 = 服务端 rank 实长(≤5)+ 尾段;rank 超五(异常夹具)也原样透出
  // (前端零截断、零补位:截与凑都是服务端哨兵纪律的职责面)。
  it('rank 实长 = 榜面行数源(两三枚不硬凑五;前端零截断零补位)', () => {
    const b2 = board('model_vendor')
    b2.rank = b2.rank.slice(0, 2)
    b2.buckets = b2.buckets.map(bk => ({ ...bk, rank: ((bk as unknown as { rank?: string[] }).rank ?? []).slice(0, 2) }))
    const rows2 = rankRowsWithTail(b2, othersLabelOf())
    expect(rows2.length, '两枚有量组 = 2 名次行 + 1 尾段(不凑五)').toBe(3)
    const b0 = board('model_vendor')
    b0.rank = []
    b0.buckets = b0.buckets.map(bk => ({ ...bk, rank: [] as string[] }))
    const rows0 = rankRowsWithTail(b0, othersLabelOf())
    expect(rows0.length, '零有量组 = 仅尾段(rest 兜底)').toBe(1)
    expect(rows0[0]!.key).toBe(REST_KEY)
  })

  it('COBALT D2(令②):rest 无量 ⇒ 不追加空「其它」段(段数 < 6)', () => {
    const b = board('model_vendor')
    // 前五已覆盖全部有量组 ⇒ rest 恒 0
    b.rest = { calls: 0, total_tokens: 0, share: 0 }
    b.buckets = b.buckets.map(bk => ({ ...bk, rest: { calls: 0, total_tokens: 0, bucket_share: 0 } }))
    expect(hasTailOf(b), 'rest 无量 ⇒ 尾段缺席').toBe(false)
    // 三个消费面(柱段名 / 色板 / sr 等值轨)段数同源一致 = 前五
    expect(boardParts(b, 'day', 'calls').seriesNames).toHaveLength(b.rank.length)
    expect(boardParts(b, 'day', 'calls').rows[0]!.values).toHaveLength(b.rank.length)
    expect(seriesColorsOf(b)).toHaveLength(b.rank.length)
    expect(rankRowsWithTail(b, othersLabelOf())).toHaveLength(b.rank.length)
    // 有量 ⇒ 三面同步追加(回归位)
    const withRest = board('model_vendor')
    expect(hasTailOf(withRest)).toBe(true)
    expect(rankRowsWithTail(withRest, othersLabelOf())).toHaveLength(withRest.rank.length + 1)
  })

  it('NICKEL D2:段名集不含三名同义尾(其余/其他厂商/未知厂商)', () => {
    const b = board('model_vendor')
    const names = [...boardParts(b, 'day', 'calls').seriesNames, othersLabelOf()]
    for (const banned of ['ranking.rest', 'modelVendor.other', 'modelVendor.unknown']) {
      expect(names, `${banned} 不得再出现(令②:仅前五 + 其它)`).not.toContain(banned)
    }
    expect(names[names.length - 1]).toBe('ranking.others')
  })
  it('客户端维:行名 = 服务端直出 display_name(D11 契约位);缺名回落闭集 i18n', () => {
    const b = board('client')
    b.rank = [
      { name: 'ZCode', key: 'zcode', calls: 2, total_tokens: 22, share: 1 },
      // 缺名行(服务端未给 display_name)= 唯一回落入口(NICKEL D2:哨兵不再上榜)
      { name: null, key: 'other', calls: 1, total_tokens: 11, share: 0.5 },
    ]
    const rows = rankRows(b)
    expect(rows[0]?.label).toBe('ZCode') // 注册表 display_name(DB ∪ 内置)直出
    expect(rows[1]?.label).toBe('其他客户端') // 缺名 → clientLabelOf i18n 回落
    // PLUMBUM_V1 D1(令⑩):客户端键 = lobe 应用键 ⇒ **零映射**直出
    expect(rankIconKeyOf('client', 'claudecode')).toBe('claudecode')
    expect(rankIconKeyOf('client', 'zai')).toBe('zai')
    expect(rankIconKeyOf('client', 'openwebui')).toBe('openwebui')
    // 池内未命中由 BrandIcon 判定不渲染(键解析不再兼任「有无素材」判定)
    expect(rankIconKeyOf('client', 'no-such-app')).toBe('no-such-app')
    expect(rankIconKeyOf('client', '')).toBeUndefined()
    expect(rankIconKeyOf('model', 'anything')).toBeUndefined()
  })
  it('名次行吃服务端序与份额(calls/tokens/share 原值直出)', () => {
    const rows = rankRows(board('model'))
    expect(rows[0]).toMatchObject({ key: 'alpha', calls: 60, tokens: 660, share: 0.6 })
  })
})

describe('seriesColorsOf = 榜色单源(OPAL_V1 D9/AC-09)', () => {
  /** 榜行夹具:键 + 可选 vendor_key(模型维呈现投影)+ 可选行级 color(D11) */
  const row = (
    key: string,
    vendorKey: string | null | undefined = undefined,
    calls = 60,
  ): AnalyticsRankBoard['rank'][number] => ({
    name: key,
    key,
    vendor_key: vendorKey,
    color: null,
    calls,
    total_tokens: calls * 11,
    share: 0.5,
  })

  it('厂商维:品牌资产色优先(anthropic → #F1F0E8,资产锚)', () => {
    const b = board('model_vendor')
    b.rank = [row('anthropic'), row('openai')]
    expect(brandAssetColor('anthropic')).toBe('#F1F0E8') // 前置:资产表有值
    expect(seriesColorsOf(b)[0]).toBe('#F1F0E8')
  })

  it('厂商维:无资产键回落派生色(openai → deriveColorOf,钉值 #7990d2)', () => {
    const b = board('model_vendor')
    b.rank = [row('openai')]
    expect(brandAssetColor('openai')).toBeNull() // 前置:无资产(mono)
    expect(deriveColorOf('openai')?.light).toBe('#7990d2') // 前置:D8 golden
    expect(seriesColorsOf(b)[0]).toBe('#7990d2')
  })

  it('模型维:柱色 = vendor_key 的厂商色(服务端 classify 投影)', () => {
    const b = board('model')
    b.rank = [row('gemini-2.5-pro', 'google', 60)]
    expect(seriesColorsOf(b)[0]).toBe(deriveColorOf('google')?.light)
  })

  it('模型维:缺 vendor_key(旧夹具)按模型名派生 —— 确定性,非取模色板', () => {
    const b = board('model')
    b.rank = [row('gemini-2.5-pro', undefined, 60)]
    expect(seriesColorsOf(b)[0]).toBe(deriveColorOf('gemini-2.5-pro')?.light)
  })

  it('模型维:哨兵 vendor_key(unknown)→ 中性 --muted', () => {
    const b = board('model')
    b.rank = [row('some-private-model', 'unknown', 60)]
    expect(seriesColorsOf(b)[0]).toBe('var(--muted)')
  })

  it('厂商维:哨兵键(other/unknown)→ 中性 --muted', () => {
    const b = board('model_vendor')
    b.rank = [row('other', null), row('unknown', null)]
    expect(seriesColorsOf(b).slice(0, 2)).toEqual(['var(--muted)', 'var(--muted)'])
  })

  it('客户端维:行级色缺省(null)→ 派生色(未登记色 = 全派生)', () => {
    const b = board('client')
    b.rank = [row('zcode', null, 2)]
    expect(deriveColorOf('zcode')?.light).toBeDefined() // 前置:派生色可达
    expect(seriesColorsOf(b)[0]).toBe(deriveColorOf('zcode')?.light)
  })

  it('客户端维:登记色优先于派生色(D11 契约位:服务端行级 color 直出)', () => {
    const b = board('client')
    b.rank = [{ ...row('zcode', null, 2), color: '#123456' }]
    expect(seriesColorsOf(b)[0]).toBe('#123456')
  })

  it('客户端维:哨兵键(other)→ 中性 --muted(与厂商维同律)', () => {
    const b = board('client')
    b.rank = [row('other', null, 1)]
    expect(seriesColorsOf(b)[0]).toBe('var(--muted)')
  })

  it('「其余」段恒 --muted(三维末位皆中性)', () => {
    for (const dim of ['model', 'model_vendor', 'client'] as const) {
      const b = board(dim)
      b.rank = [row('alpha', dim === 'model' ? 'openai' : undefined)]
      const out = seriesColorsOf(b)
      expect(out[out.length - 1]).toBe('var(--muted)')
    }
  })

  it('长度 = rank 行数 + 1(前五段 + 其余段)', () => {
    const b = board('model_vendor')
    b.rank = [row('openai'), row('anthropic')]
    expect(seriesColorsOf(b)).toHaveLength(3)
  })

  it('负控:输出零 `var(--chart-`(禁取模色板回潮)', () => {
    const b = board('model_vendor')
    b.rank = [row('openai'), row('anthropic'), row('google')]
    const out = seriesColorsOf(b)
    for (const c of out) expect(c).not.toMatch(/var\(--chart-\d\)/)
  })

  it('纯函数无状态:两次调用同数组(确定性)', () => {
    const b = board('client')
    b.rank = [row('zcode', null, 2), row('codex', null, 1)]
    expect(seriesColorsOf(b)).toEqual(seriesColorsOf(b))
  })
})
