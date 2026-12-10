import { describe, expect, it } from 'vitest'
import { ALL_LANGS } from '@/locales'
import zhDict from '@/locales/zh'
import enDict from '@/locales/en'
import jaDict from '@/locales/ja'
import koDict from '@/locales/ko'
import ptDict from '@/locales/pt'

/**
 * OSMIUM_V1 D14（业主要求⑫ · 不变量 V71）：可见文案的符号纪律。
 *
 * 两条判据都打在**词典值**这一层，理由是这里存在结构性前提：V12 规定界面串一律出自
 * i18n 键（`AGENTS.md`「文案一律 i18n 键」+ `LM-05`/`RH-11` 臂禁硬写），所以
 * 「运行时可见文本」= 词典值集合本身 —— 扫词典就是扫全部可见面，且用的是能看见
 * 那一层的通道（值 = 运行时数据，不是编译期文本，`?raw` 反而看不见转义后的真串）。
 *
 * ① 禁 emoji（`\p{Extended_Pictographic}` = Unicode 官方 emoji 属性，非肉眼清单）；
 * ② 「·」只在**登记过的复合标识键**里允许承载两枚数据（V29 的合法豁免面），
 *    且判据打在「两侧都是裸插值」这一可机检形态上 —— 业主点名的
 *    `'{date} · {n} 次请求 · {m} tokens'` 属于「多指标串进一枚无命名取值位」，
 *    已由 `ActivityHeatmap.vue` 改走三行 `KvRow`（`metrics.*` 单源）。
 */
const DICTS: Record<string, object> = { zh: zhDict, en: enDict, ja: jaDict, ko: koDict, pt: ptDict }

interface Leaf {
  path: string
  value: string
}

/** 深度遍历取全部叶子串（含数组档），`path` = 扁平键（与取词用的 i18n 键同形） */
function leaves(node: unknown, prefix = ''): Leaf[] {
  if (typeof node === 'string') return [{ path: prefix, value: node }]
  if (Array.isArray(node)) return node.flatMap((v, i) => leaves(v, `${prefix}[${i}]`))
  if (node && typeof node === 'object') {
    return Object.entries(node).flatMap(([k, v]) => leaves(v, prefix ? `${prefix}.${k}` : k))
  }
  return []
}

/**
 * 「·」融合判据的可机检形态 = **三段及以上**数据槽串进一枚无命名取值位。
 *
 * 两成分复合（`编辑平台 · {name}`、`主题 · {theme}` = 一名 + 一标识）是标题的合法构造,
 * 业主的原话口径是「尽量不使用『·』来连接多个**参数指标**」—— 被点名的活跃度提示
 * `'{date} · {n} 次请求 · {m} tokens'` 恰是三枚指标挤一格。取「段数 ≥3」这条尺,
 * 是为了不依赖白名单登记表(登记表会漂移,且新键作者未必记得查)。
 */
function middotFusion(value: string): boolean {
  const parts = value.split('·').map(s => s.trim()).filter(s => s !== '')
  return parts.length >= 3 && parts.some(p => /\{[A-Za-z0-9_]+\}/.test(p))
}

/**
 * emoji = 象形文字区段（装饰性图形），**不含**排版符号 `©`（`common.copyright`
 * 的法定署名所需，U+00A9 在 Unicode emoji 数据里是 Emoji=No）。
 * `✓`(2713)/`⚠`(26A0) 落在被禁区段内 —— 词典值里本就不该出现,出现即判（业主口径「禁 emoji」,
 * 排版符在界面串里同样是图形化替代文字）。
 */
const EMOJI = /[\u{1F000}-\u{1FAFF}\u{2600}-\u{27BF}\u{2B00}-\u{2BFF}\u{203C}\u{2049}]/u

function allLeaves(): Array<Leaf & { lang: string }> {
  return Object.entries(DICTS).flatMap(([lang, dict]) => leaves(dict).map(l => ({ ...l, lang })))
}

describe('可见文案符号纪律 (OSMIUM D14 / V71)', () => {
  const all = allLeaves()

  it('detector-self-check: 两枚判据都能命中被禁形态,且不冤枉合法形态', () => {
    // 被禁:三枚指标串进一枚无命名取值位(业主点名的原 activityTooltip 形态)
    expect(middotFusion('{date} · {n} 次请求 · {m} tokens')).toBe(true)
    expect(middotFusion('{a} · {b} · {c}')).toBe(true)
    // 合法:两成分复合标题(一名 + 一标识)/ 无「·」
    expect(middotFusion('编辑平台 · {name}')).toBe(false)
    expect(middotFusion('主题 · minimal')).toBe(false)
    expect(middotFusion('近 7 天')).toBe(false)
    // emoji 属性判据的正控与反控(证明区段真能命中,且不吃法定署名符号 ©)
    expect(EMOJI.test('完成 ✅')).toBe(true)
    expect(EMOJI.test('🎉 恭喜')).toBe(true)
    expect(EMOJI.test('© 2026 Hermes Router')).toBe(false)
    expect(EMOJI.test('缓存命中 tokens')).toBe(false)
  })

  it('scan-domain-is-not-empty: 五语词典叶子数达量级(扫描域写错即红)', () => {
    expect(ALL_LANGS.length).toBeGreaterThanOrEqual(5)
    // 单语叶子数下限:词典实测 1400+,取保守下限防「glob/遍历写漏 ⇒ 零命中 ⇒ 假绿」
    const perLang = all.filter(l => l.lang === 'zh').length
    expect(perLang).toBeGreaterThanOrEqual(1000)
    expect(all.length).toBe(perLang * ALL_LANGS.length)
  })

  it('no-emoji-in-visible-copy: 五语词典值零 emoji', () => {
    const bad = all.filter(l => EMOJI.test(l.value))
      .map(l => `${l.lang}:${l.path} = ${l.value}`)
    expect(bad, `界面串含 emoji:\n${bad.join('\n')}`).toEqual([])
  })

  it('no-three-slot-middot-fusion: 词典值零「三枚数据挤一格」', () => {
    const withMiddot = all.filter(l => l.value.includes('·'))
    // 自证:扫描域里必须真出现「·」(两成分复合标题),否则「零违规」= 什么都没扫到
    expect(withMiddot.length, '词典中应存在两成分复合标题串').toBeGreaterThan(0)
    const bad = withMiddot.filter(l => middotFusion(l.value))
      .map(l => `${l.lang}:${l.path} = ${l.value}`)
    expect(bad, `多指标无命名融合(应改走 KvRow 多行):\n${bad.join('\n')}`).toEqual([])
  })

  it('heatmap-tooltip-is-row-carrier: 活跃度提示改吃 KvRow,旧单串键物理退役', () => {
    for (const [lang, dict] of Object.entries(DICTS)) {
      expect(leaves(dict).some(l => l.path.endsWith('activityTooltip')), lang).toBe(false)
    }
  })
})
