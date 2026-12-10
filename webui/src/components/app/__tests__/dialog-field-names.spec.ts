import { describe, expect, it } from 'vitest'

/**
 * STACK_V1 A11-06（P2）：弹层里的表单域必须有可访问名。
 *
 * **为什么判据落在这里，而不是台账原案的「e2e 开框再扫」**（实测后改判）：
 * ① 触发面根本不可通用定位 —— 全站 **24 处** `xOpen.value = true` 逐条看过，**全部**坐在
 *   处理函数里（`openWallet(row)` / 行点击 / 菜单项回调），赋值点周围既没有 `<Button`
 *   也没有 `<DialogTrigger`（实测计数 0/0/24，本地探针）⇒ 要泛化点击必须先给 24 个
 *   入口造 `data-testid` 再逐个写旅程，覆盖上限就是那 24 个框；
 * ② 静态扫描覆盖的是**全部 32 段弹层、69 枚控件**，且新写的弹层自动在判据内 ——
 *   开框旅程做不到「以后也管得住」这一条。
 * 原案的 axe-on-open 腿并不作废：它判的是对比度/布局类规则，那些 jsdom 与静态面都测不到，
 * 等真有通用触发面时再补，**不装空转腿**（本仓既有纪律）。
 *
 * 规则（与 axe 的 `label`/`aria-input-field-name` 同判据，取静态可判的那半）：一枚表单控件
 * 要么坐在带 `FieldLabel`/`FieldLegend` 的 `<Field>` 里，要么自带 `aria-label(ledby)`，
 * 要么与同段里 `for="X"` 的 `<Label>` 经 `id="X"` 配对。三者全无 ⇒ 无名控件。
 */

const CONTROL_RE = /<(Input|PasswordInput|NumberInput|Textarea|SelectTrigger|Checkbox|Switch|MultiSelectCombobox|DatePicker|DateRangePicker|InputOTP)\b/g
const LAYER_RE = /<(Dialog|AlertDialog|Sheet|Drawer)\b[\s\S]*?<\/\1>/g

interface Hit {
  file: string
  control: string
  at: number
}

/** 控件所在的那枚 `<Field>` 区间（无则 null）。
 *  ⚠ `<Field` 前缀同时命中 `<FieldLabel>`/`<FieldError>`/`<FieldDescription>` ——
 *  真容器要求 `<Field` 之后紧跟空白或 `>`。 */
function enclosingField(block: string, index: number): string | null {
  let open = -1
  for (const m of block.matchAll(/<Field(?=[\s>])/g)) {
    const at = m.index ?? 0
    if (at >= index) break
    open = at
  }
  if (open < 0) return null
  const close = block.indexOf('</Field>', index)
  return close < 0 ? block.slice(open) : block.slice(open, close)
}

/** 控件标签自己的属性串（从 `<X` 到匹配的 `>`；引号里的 `>` 不算终点 —— AC-04 同型坑） */
function tagAttrs(block: string, index: number): string {
  const rest = block.slice(index)
  let quote = ''
  for (let i = 0; i < rest.length; i++) {
    const ch = rest[i]
    if (quote) { if (ch === quote) quote = ''; continue }
    if (ch === '"' || ch === '\'') { quote = ch; continue }
    if (ch === '>') return rest.slice(0, i + 1)
  }
  return rest
}

/** 组合控件把「名」做成入参、由组件内部落到真正的可聚焦元素上
 *  (`MultiSelectCombobox` 的 `label` ⇒ 触发钮与搜索框的 `aria-label`)。
 *  裸输入件(Input/Textarea/SelectTrigger/…)没有这个 prop，不接受它当名字来源。 */
const NAMING_BY_PROP = new Set(['MultiSelectCombobox', 'DatePicker', 'DateRangePicker'])

function namedBy(block: string, attrs: string, at: number, control: string): boolean {
  if (/aria-label|aria-labelledby/.test(attrs)) return true
  if (NAMING_BY_PROP.has(control) && /:label=|\blabel="/.test(attrs)) return true
  const id = /\bid="([^"]+)"/.exec(attrs)?.[1] ?? undefined
  if (id && new RegExp(`for="${id}"`).test(block)) return true
  const field = enclosingField(block, at)
  if (field && /<FieldLabel|<FieldLegend|<label[\s>]/.test(field)) return true
  return false
}

describe('弹层内表单域可访问名 (A11-06)', () => {
  const sources = import.meta.glob<string>([
    '../../../{pages,components,oauth,console}/**/*.vue',
    '!**/ui/**',
    '!**/__tests__/**',
  ], { query: '?raw', import: 'default', eager: true })

  const layers: string[] = []
  const unnamed: Hit[] = []
  let controls = 0

  for (const [key, src] of Object.entries(sources)) {
    const file = key.replace(/^(?:\.\.\/)+/, '')
    for (const layer of src.matchAll(LAYER_RE)) {
      layers.push(file)
      const layerStart = layer.index ?? 0
      for (const c of layer[0].matchAll(CONTROL_RE)) {
        const at = c.index ?? 0
        const control = c[1] ?? ''
        controls += 1
        const attrs = tagAttrs(layer[0], at)
        if (!namedBy(layer[0], attrs, at, control)) {
          const abs = layerStart + at
          unnamed.push({
            file,
            control,
            at: src.slice(0, abs).split('\n').length,
          })
        }
      }
    }
  }

  it('扫描器自己看得见东西（弹层段与控件计数的下限自证）', () => {
    expect(Object.keys(sources).length, '扫描面缩水 ⇒ 本文件全部判据空转').toBeGreaterThanOrEqual(80)
    expect(layers.length, '弹层段数低于实测 32 ⇒ glob 或标签形态漂了').toBeGreaterThanOrEqual(30)
    expect(controls, '弹层内控件数低于实测 69 ⇒ 夹具失效').toBeGreaterThanOrEqual(60)
  })

  it('零枚无名控件（每条违规指名文件与控件）', () => {
    expect(unnamed.map(h => `${h.file}:${h.at} <${h.control}>`).sort(), '弹层里有无名表单域').toEqual([])
  })
})
