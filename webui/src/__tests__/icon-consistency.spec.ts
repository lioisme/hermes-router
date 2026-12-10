/**
 * AURUM_V2 D9 —— 图标一致性静态门禁。
 * **ZINC_V1 D7 改判**（第八十一次业主令⑦；R-ZN-04）。
 *
 * 业主令⑤（AURUM_V2）：「测试人员」「撤销全部会话」没有图标，类似的问题都要求处理。
 * 业主令⑦（ZINC_V1）：「**用量趋势菜单选项去掉图标**」。
 *
 * 两条令不冲突 —— 它们说的是**两类不同的菜单项**，本尺按语义分档（而不是按名字一刀切）：
 *
 *  * **动作项**（`DropdownMenuItem` / `DropdownMenuCheckboxItem`）= 点一下**做事**
 *    ⇒ 必须带图标（令⑤：无图标的动作项在长列表里不可扫读）；
 *  * **单选项**（`DropdownMenuRadioItem`）= 点一下**换选中值**，状态由官方勾选指示
 *    承载 ⇒ **必须零图标**（令⑦：每个选项前置同一枚图标 = 零信息量的视觉噪声，
 *    且与勾选指示构成两条互相抢注意力的通道）。
 *
 * 「同一枚图标重复 N 次」是这里的关键判据：图标的价值是**区分**，不是装饰。
 * 单选组里所有项共用一个图标 = 装饰；动作组里每项各有各的图标 = 区分。
 *
 * 判据双向（绿 = 动作项有图标 ∧ 单选项无图标），负控在 `polonium_gates.test.mjs`
 * 的 `appbar_order` 组（加回图标即红）。
 */
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'

const SRC = resolve(process.cwd(), 'src')

function walk(dir: string): string[] {
  const out: string[] = []
  for (const name of readdirSync(dir)) {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) out.push(...walk(p))
    else if (p.endsWith('.vue')) out.push(p)
  }
  return out
}

/** 逐 `DropdownMenu*Item` 块抽取「起始行 + 块文本」。 */
function itemBlocks(file: string): Array<{ line: number, tag: string, block: string }> {
  const lines = readFileSync(file, 'utf8').split('\n')
  const out: Array<{ line: number, tag: string, block: string }> = []
  for (let i = 0; i < lines.length; i++) {
    const m = /<DropdownMenu(Item|CheckboxItem|RadioItem)\b/.exec(lines[i]!)
    if (!m) continue
    const tag = `DropdownMenu${m[1]}`
    let depth = 0
    let j = i
    const block: string[] = []
    for (; j < lines.length; j++) {
      block.push(lines[j]!)
      depth += (lines[j]!.match(new RegExp(`<${tag}\\b`, 'g')) ?? []).length
      depth -= (lines[j]!.match(new RegExp(`</${tag}>`, 'g')) ?? []).length
      if (depth <= 0 && j > i) break
    }
    out.push({ line: i + 1, tag, block: block.join('\n') })
  }
  return out
}

const HAS_ICON = /MorphIcon|<img|:icon|icon=/

describe('AURUM_V2 D9 / ZINC_V1 D7 图标一致性', () => {
  it('动作项（Item / CheckboxItem）每个都带图标；单选项（RadioItem）一律零图标', () => {
    const files = walk(SRC).filter(f => !f.includes('/components/ui/'))
    const actionless: string[] = []
    const radioWithIcon: string[] = []
    for (const f of files) {
      for (const { line, tag, block } of itemBlocks(f)) {
        if (tag === 'DropdownMenuRadioItem') {
          if (HAS_ICON.test(block)) radioWithIcon.push(`${f}:${line}`)
        }
        else if (!HAS_ICON.test(block)) {
          actionless.push(`${f}:${line}`)
        }
      }
    }
    expect(actionless, `无图标的动作菜单项：${actionless.join(', ')}`).toEqual([])
    expect(
      radioWithIcon,
      `带图标的单选菜单项（令⑦：单选语义由勾选指示承载，图标是零信息量装饰）：${radioWithIcon.join(', ')}`,
    ).toEqual([])
  })

  it('CALIFORNIUM D6(CF-16):数据驱动 RowActions items 每项带 icon（字面模板探不到的盲区收口）', () => {
    // RowActions = 行尾动作唯一入口(BROMINE D2);items 是数据非模板 ⇒ 上面的
    // DropdownMenuItem 块扫描探不到。判据 = 逐调用点的 items 数组文本内,
    // `onSelect:` 出现次数 === `icon:` 出现次数(每动作项恰一枚)。类型面双保险:
    // RowActionItem.icon 已改必填(CALIFORNIUM D6),script 侧构造的数组由 vue-tsc 直拦。
    const blind: string[] = []
    for (const f of walk(SRC).filter(f => !f.includes('/components/ui/'))) {
      const text = readFileSync(f, 'utf8')
      for (const m of text.matchAll(/<RowActions\s+:items="\[([\s\S]*?)\]"/g)) {
        const group = m[1]!
        const selects = (group.match(/onSelect:/g) ?? []).length
        const icons = (group.match(/\bicon:/g) ?? []).length
        if (selects > 0 && selects !== icons) {
          const line = text.slice(0, m.index).split('\n').length
          blind.push(`${f}:${line} (onSelect=${selects} vs icon=${icons})`)
        }
      }
    }
    expect(blind, `数据驱动菜单项缺图标：${blind.join(', ')}`).toEqual([])
  })
})
