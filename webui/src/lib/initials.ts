/**
 * 人物头像单字素(RUTHENIUM_V1 D8/V93):头像文本 = 显示名的**首字素**大写 ——
 * admin → "A"。grapheme 感知(Intl.Segmenter):汉字 / emoji / 组合字符各取一个
 * 完整字素;「取前两字符」式多字缩写禁回潮(RU-H4 静态臂)。
 * 特例:大写化后不再是单字素(ß → SS)时保留原形,避免头像里塞进两个字母。
 * 空名回退 `'·'` 单源(原 AppbarUser 内联字面量收编于此)。
 */
const SEGMENTER =
  typeof Intl !== 'undefined' && 'Segmenter' in Intl
    ? new Intl.Segmenter(undefined, { granularity: 'grapheme' })
    : null

export function firstGrapheme(name: string): string {
  const trimmed = name.trim()
  if (!trimmed) return '·'
  let first: string
  if (SEGMENTER) {
    const head = SEGMENTER.segment(trimmed)[Symbol.iterator]().next()
    if (head.done) return '·'
    first = head.value.segment
  } else {
    first = Array.from(trimmed)[0] ?? '·'
  }
  if (first === '·') return first
  // 输出恒为 NFC 规范形:分解形字素(e + ◌́)规范成单码点 é,展示等价且比较稳定。
  const upper = first.normalize('NFC').toUpperCase()
  if (SEGMENTER) {
    const graphemes = Array.from(SEGMENTER.segment(upper), s => s.segment)
    return graphemes.length === 1 ? upper : first
  }
  return Array.from(upper).length === 1 ? upper : first
}
