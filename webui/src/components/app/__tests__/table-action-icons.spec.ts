import { describe, expect, it } from 'vitest'

/**
 * 表格列表动作钮风格门禁(WO-118 令②改判;业主 2026-11-07/11-08 拍板)。
 *
 * 历史:MOSCOVIUM_V1 D9(WO-114 令④)曾把本判据定为「行内钮 = 图标」;WO-118 令②
 * 业主改判 = **恢复 TG11 之前的文本钮风格**(仅表格列表范围)。本判据随批反转:
 *  - 表格列表(`<TableRow>` 块内)平铺动作钮 = **文本钮**(禁 icon-only,
 *    `size="icon*"` 命中即红);
 *  - 行尾「更多」下拉触发器(`data-testid="row-more"` / aria-label=moreActions)
 *    与菜单载体(DropdownMenuContent 内)豁免 —— 菜单触发器与菜单项不在钮面判据;
 *  - 表格外(页/卡头 CTA、对话框 footer、表单、Kv 行内编辑)不在本判据面。
 * 负控样例自证:判据必须能命中被禁形态,否则零命中毫无意义。
 * 与 node 门禁 `table_conformance.mjs` TC-03(改判版)双臂同向。
 */
const SOURCES: Array<{ file: string, code: string }> = Object.entries(
  import.meta.glob<string>(['../../../{pages,components,oauth}/**/*.vue', '!**/__tests__/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)
  .map(([file, code]) => ({ file: file.replace(/^.*\/src\//, ''), code }))

function stripMenuBlocks(block: string): string {
  return block.replace(/<DropdownMenuContent\b[\s\S]*?<\/DropdownMenuContent>/g, '')
}

describe('表格列表动作钮文本风(令②改判)', () => {
  it('判据可触达:icon-only 行钮负控样例必被命中', () => {
    const sample = `<TableRow><TableCell><Button size="icon-sm"><MorphIcon :icon="Trash2" /></Button></TableCell></TableRow>`
    expect(/size="icon/.test(sample)).toBe(true)
  })

  it('table-rows-text-buttons: 表格行内平铺动作钮零 icon-only(下拉触发器豁免)', () => {
    const bad: string[] = []
    for (const { file, code } of SOURCES) {
      if (!code.includes('<TableRow')) continue
      for (const m of code.matchAll(/<TableRow\b[\s\S]*?<\/TableRow>/g)) {
        const block = stripMenuBlocks(m[0])
        for (const b of block.matchAll(/<Button\b[\s\S]*?<\/Button>/g)) {
          const btn = b[0]
          if (!/size="icon/.test(btn)) continue
          // 豁免 = 行尾「更多」下拉触发器(row-more 测试 id / moreActions 可访问名,含绑定式)
          if (/row-more|moreActions/.test(btn)) continue
          bad.push(file)
        }
      }
    }
    expect(
      [...new Set(bad)],
      `表格行内 icon-only 动作钮(WO-118 令②:行内动作钮 = 文本钮;行尾下拉触发器豁免):\n${[...new Set(bad)].join('\n')}`,
    ).toEqual([])
  })
})
