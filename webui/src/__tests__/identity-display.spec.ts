import { describe, expect, it } from 'vitest'

/**
 * RUTHENIUM_V1 D3/V91 身份显示门禁(业主要求④「上游模型显示 #16」族的类判据)。
 *
 * ① **内部自增编号禁出展示位**:`?? \`#${…}\`` 字面形态(回退把行 id 当身份呈现);
 * ② **截断分页字典禁作展示反查**:`*ById*.get(x)?.slug|name ??` 形态 ——
 *    CAESIUM_V1 D9 根治过的「首 100 条当身份字典」同类;归属一律吃服务端富化行列
 *    (`channel_slug` / `plan_name`,RUTHENIUM D3)。
 *
 * 在册豁免:`lib/batchErrorLabel.ts` 的 `#<n>: <error>` 批量错误后缀(TERMS §2)
 * —— 单 `?` 三元形,不落本扫描的两条禁形;该文件零 ById 字典。
 * 判据面 = 业务面源码结构;扫描器自证与下限断言沿用 `field-label-a11y.spec.ts`
 * 在册教训:glob 空命中会让「零违规」变成假绿,故正则本体须先过样例自证。
 */
const SOURCES = Object.entries(
  import.meta.glob<string>(['../{pages,components,oauth,lib,stores}/**/*.{vue,ts}', '!**/__tests__/**', '!**/ui/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)

/** 禁形①:`?? \`#${…}\`` —— 内部编号回落成展示身份。 */
const HASH_ID_FALLBACK = /\?\?\s*`#\$\{/
/** 禁形②:字典反查展示位(正查缺项回落,而非吃行内富化列)。 */
const DICT_DISPLAY_LOOKUP = /ById\w*(?:\.value)?\.get\([^)]*\)\?\.(?:slug|name)\s*\?\?/
/** 禁形③:Vue 模板直出 `#{{ row.gift_id }}` / `#{{ r.virtual_model_id }}`。 */
const HASH_ID_TEMPLATE = /#\{\{\s*[\w.]+(?:\.|_)id\b/
/** 禁形④:TS 模板串直出 `#${row.gift_id}`(行序号/attempts 不在扫描面)。 */
const HASH_ID_INTERPOLATION = /#\$\{\s*[\w.]+(?:\.|_)id\b/
/** 注释里的反例不算展示位(HTML/块/行注释统一剥离)。 */
const stripComments = (src: string): string =>
  src
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/^\s*\/\/.*$/gm, '')

describe('身份显示单源 (RUTHENIUM D3/V91)', () => {
  it('scan-surface-non-empty: 业务面采集非空(空 glob = 假绿)', () => {
    expect(SOURCES.length).toBeGreaterThanOrEqual(60)
  })

  it('scanner-self-test: 两条禁形正则必须命中合成样例(防正则写死恒假)', () => {
    const sampleA = "const t = dict.get(id) ?? `#${id}`"
    expect(HASH_ID_FALLBACK.test(sampleA)).toBe(true)
    const sampleB = 'const s = channelsById.get(m.channel_id)?.slug ?? ""'
    const sampleB2 = 'const s = planNameById.value.get(p.plan_id)?.name ?? t("x")'
    expect(DICT_DISPLAY_LOOKUP.test(sampleB)).toBe(true)
    expect(DICT_DISPLAY_LOOKUP.test(sampleB2)).toBe(true)
    expect(HASH_ID_TEMPLATE.test('<span>#{{ row.gift_id }}</span>')).toBe(true)
    expect(HASH_ID_TEMPLATE.test('<span>#{{ i + 1 }}</span>')).toBe(false)
    expect(HASH_ID_INTERPOLATION.test('label: `#${r.virtual_model_id}`')).toBe(true)
    expect(HASH_ID_INTERPOLATION.test('label: `#${r.attempts}`')).toBe(false)
    // 合法形态不得误伤:行内富化列回落占位符
    expect(HASH_ID_FALLBACK.test('const t = row.plan_name ?? EMPTY_VALUE')).toBe(false)
    expect(DICT_DISPLAY_LOOKUP.test('const t = qualifiedName({ vendor_model_id: p.vendor_model_id, channel_slug: p.channel_slug })')).toBe(false)
    // batchErrorLabel 的单 `?` 三元形不属禁形(在册豁免,TERMS §2)
    expect(HASH_ID_FALLBACK.test('return hasId ? `#${id}: ${error}` : String(error)')).toBe(false)
  })

  it('no-hash-id-fallback: 展示位零 `?? `#${…}`` 回落', () => {
    const hits = SOURCES.filter(([, src]) => HASH_ID_FALLBACK.test(src))
    expect(
      hits,
      `内部编号回落展示位(V91 禁形①): ${hits.map(([f]) => f).join(', ')}`,
    ).toEqual([])
  })

  it('no-hash-id-template: 模板/插值零内部编号直出', () => {
    const hits = SOURCES.filter(([, src]) => {
      const code = stripComments(src)
      return HASH_ID_TEMPLATE.test(code) || HASH_ID_INTERPOLATION.test(code)
    })
    expect(
      hits,
      `内部编号直出展示位(V91 禁形③④): ${hits.map(([f]) => f).join(', ')}`,
    ).toEqual([])
  })

  it('no-dictionary-display-lookup: 展示位零截断字典反查', () => {
    const hits = SOURCES.filter(([, src]) => DICT_DISPLAY_LOOKUP.test(src))
    expect(
      hits,
      `字典反查展示位(V91 禁形②,归属须吃服务端富化列): ${hits.map(([f]) => f).join(', ')}`,
    ).toEqual([])
  })
})
