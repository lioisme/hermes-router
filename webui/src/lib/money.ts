import { numberLocale } from './locale'

/** 币种恒 USD(计价本就是美元),**制式随语种**(NU-01)⇒ 只 locale 化分隔符与符号位置。
 *
 * **OSMIUM_V1 D7(业主要求⑥)**:`currencyDisplay:'narrowSymbol'` = CLDR 为「同一币种在不同
 * 语种下要不要消歧」准备的官方显示档。缺省档(`standard`)在 zh/ja/ko/pt 给 `US$`
 * (与 CAD/AUD 消歧),en 才给 `$` —— 业主要的是 `$`,而这是**显示档**问题,不是翻译问题:
 * 分隔符与符号位置仍出自 `numberLocale()`,NU-01「制式随语种」零让步。 */
const usd = (opts: Intl.NumberFormatOptions) =>
  new Intl.NumberFormat(numberLocale(), {
    style: 'currency',
    currency: 'USD',
    currencyDisplay: 'narrowSymbol',
    ...opts,
  })

/** 两档金额制式的固定入参:精确两位 / 极小值有效三位。缺省档 = 两位(原 ZENITH D3 兜底轨)。 */
const USD_TWO = { minimumFractionDigits: 2, maximumFractionDigits: 2 } as const

/** 后端 cost/prices 为美元数值（可为 0.00034 量级）；展示自适应有效位。
 *  ZENITH_V1 D3:null/undefined/NaN → 零金额(**数值禁 null 占位**;串随语种,
 *  en `US$0.00` / pt `US$ 0,00`,不再是硬编码的 `$0.00`) */
export function formatUsd(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return usd(USD_TWO).format(0)
  // URANIUM D6(令⑦):负零无显示语义(Intl 会渲染「-$0.00」)—— 归一为 0,
  // 性质方向由 walletKind.amountPrefix 单源表达,格式化器只管数值。
  if (Object.is(value, -0)) value = 0
  const abs = Math.abs(value)
  if (abs > 0 && abs < 0.01) {
    return usd({ maximumSignificantDigits: 3, minimumSignificantDigits: 1 }).format(value)
  }
  return usd(USD_TWO).format(value)
}

/** 数值增减方向，不采用用户钱包流水的性质方向；零值中性。 */
export function formatDeltaUsd(amount: number): string {
  return `${amount > 0 ? '+' : amount < 0 ? '-' : ''}${formatUsd(Math.abs(amount))}`
}

/** 当前语种 USD 制式的字面(唯一来源 = 产出显示串的那同一枚格式化器)。
 *  读写两侧必须吃同一份事实:另抄一张「pt 用逗号」的表就是第二口径(NU-03)。
 *
 *  两枚币种字面都取自格式化器:显示档是 `narrowSymbol`(`$`),但**历史文本**里
 *  消歧档(`US$`)的串仍可能被用户照抄回来 ⇒ 读侧两档都剥,且都不手写表。 */
function usdShape(): { group: string, decimal: string, currency: string, wide: string } {
  const parts = usd(USD_TWO).formatToParts(1234567.89)
  const pick = (type: 'group' | 'decimal'): string =>
    parts.find(p => p.type === type)?.value ?? ''
  // 消歧档 = `symbol`(zh/pt 给 `US$`;ECMA-402 无 `standard` 这个取值,它是缺省而非合法字面)
  const wideParts = new Intl.NumberFormat(numberLocale(), {
    style: 'currency',
    currency: 'USD',
    currencyDisplay: 'symbol',
  }).formatToParts(1234567.89)
  return {
    group: pick('group') || ',',
    decimal: pick('decimal') || '.',
    currency: parts.filter(p => p.type === 'currency').map(p => p.value).join(''),
    wide: wideParts.filter(p => p.type === 'currency').map(p => p.value).join(''),
  }
}

/** 解析用户输入的美元数字；非法输入返回 undefined（绝不静默当 0）。
 *
 * **NU-03：读侧与写侧同源**(旧形态只剥前导 `$` 再 `Number(...)`,而 pt 界面自己
 * 产出 `1.234,50 US$` ⇒ 用户「照界面抄」必判非法)。归一化按**当前语种的制式**做,
 * 制式取自产出显示串的同一枚格式化器 —— 不新造第二份分隔符表。
 *
 * 序:① 剥币种字面、空白(含 NBSP / 窄 NBSP)与裸 `$`;② 串里出现了本语种小数点 ⇒
 * 去分组符、小数点换 `.`(**界面产出的串必然带小数位**,`USD_TWO` 两位是缺省,所以
 * 「照界面抄」恒走这一支);③ 只有分组符且它不是 `.` ⇒ 吃掉(`en` 的 `1,234`);
 * ④ 剩下的是**歧义串**(手打的 pt `1.234` 到底是 1234 还是 1.234)⇒ 不猜,原样交
 * `Number`,读不出就 `undefined`。金额字段里「猜错 = 一百倍」比「判非法」严重得多,
 * 这条保守性是本函数唯一的聪明处,改它必须连带改判这条。
 */
export function parseUsdInput(input: string): number | undefined {
  const trimmed = input.trim()
  if (trimmed === '') return undefined
  const { group, decimal, currency, wide } = usdShape()
  // 币种字面先剥,且**长档先行**(消歧 `US$` 晚一步就只剩孤零零的 `$`,
  // 届时 "US" 会留在串里把 Number 判成 NaN —— 实测 en 负额 `-$250,000.12` 即此)
  let s = trimmed
  for (const literal of [wide, currency]) {
    if (literal) s = s.split(literal).join('')
  }
  s = s.replace(/[\s\u00A0\u202F$]/g, '')
  if (s.includes(decimal)) s = s.split(group).join('').split(decimal).join('.')
  else if (group !== '.') s = s.split(group).join('')
  const n = Number(s)
  return Number.isFinite(n) ? n : undefined
}

/** ZENITH_V1 D3:null/undefined/NaN → '0'(数值禁 null 占位) */
export function formatNumber(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return '0'
  return new Intl.NumberFormat(numberLocale()).format(value)
}

/**
 * 折算率(比值,不是金额)与 micro 口径整数的双向换算 —— TELLUR_V1 业主拍板 A。
 *
 * 库里与线上一律存 `率 × 1e6` 整数(`payment_cny_per_usd_micros`,与 `shared::money`
 * 同一把尺),管理台填的是十进制(`7.15`)。两枚函数必须成对使用:NU-03 的判据是
 * `rateMicrosOf(rateTextOf(v)) == v`,另抄一份分隔符表或直接用 `Number()` 都会让
 * pt/其它语种的管理员「照界面抄回去 = 差一千倍」。
 */
export function rateTextOf(micros: number): string {
  // `useGrouping:false`:编辑缓冲不是展示串。当前 `pt-PT` 用不间断空格分组(round-trip
  // 本已成立),但同一语种族的 `pt-BR` 以 `.` 分组 ⇒ 带分组的 `1.000` 交回
  // `parseUsdInput` 只能按歧义串读成 `1`(它刻意不猜)。零成本地关掉这条路。
  return new Intl.NumberFormat(numberLocale(), {
    useGrouping: false,
    maximumFractionDigits: 6,
  }).format(micros / 1_000_000)
}

export function rateMicrosOf(text: string): number | undefined {
  const value = parseUsdInput(text)
  return value === undefined || value < 0 ? undefined : Math.round(value * 1_000_000)
}
