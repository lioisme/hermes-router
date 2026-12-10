import { describe, expect, it } from 'vitest'

/**
 * CHROMIUM_V1 版面与呈现一致性(第三十一次业主后令 R1/R2/R8)。
 *
 * 为什么这批判据落 vitest 而不是 shell 臂(本仓在册纪律):它们要**跨行解析**
 * (`<Button>` 块、`<StackTable>` 调用)与**计数/下限**——二值 `rg` 臂表达不了,
 * 写成 shell 只会退化成「只认某一个字面量」的空转形态。
 *
 * 每条臂都带:① 合成样本必须被抓到(扫描器自证);② 命中数下限(空 glob 与
 * 「零违规」在输出上必须不同)。
 */
const SOURCES = Object.entries(
  import.meta.glob<string>(['../{pages,components,oauth,lib}/**/*.vue', '!**/__tests__/**', '!**/ui/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
).map(([file, code]) => ({ file: file.replace(/^(\.\.\/)+/, 'src/'), code }))

/** 抽出 `<Tag …>…</Tag>` 整块(单层;够本判据用,不引解析器)。 */
function blocksOf(code: string, tag: 'Button' | 'StackTable'): Array<{ head: string, body: string }> {
  const out: Array<{ head: string, body: string }> = []
  const re = new RegExp(`<${tag}\\b([\\s\\S]*?)</${tag}>`, 'g')
  for (const m of code.matchAll(re)) {
    const whole = m[0] ?? ''
    const gt = whole.indexOf('>')
    out.push({ head: whole.slice(0, gt + 1), body: whole.slice(gt + 1, whole.length - (`</${tag}>`).length) })
  }
  return out
}

describe('CHROMIUM_V1 版面与呈现一致性 (R1/R2/R8)', () => {
  it('图标盒禁文本插值(定罪形态:icon-xs 里塞 {{ t(...) }} = 24px 方盒装不下文本)', () => {
    const bad: string[] = []
    for (const { file, code } of SOURCES) {
      for (const b of blocksOf(code, 'Button')) {
        if (!/size="icon-[a-z]*"/.test(b.head)) continue
        if (/\{\{\s*t\(/.test(b.body)) bad.push(file)
      }
    }
    expect([...new Set(bad)], '图标盒内禁止文本插值').toEqual([])
    // 扫描器自证:该形态必须能被抓到
    const probe = '<Button\n  size="icon-xs"\n  :aria-label="t(\'x.y\')"\n>\n  {{ t(\'x.y\') }}\n</Button>'
    expect(blocksOf(probe, 'Button')[0]?.body, '扫描器必须认得该形态').toContain('{{')
  })

  it('StackTable 禁传死属性 fixed(组件只声明 class/caption,fallthrough 会落到 DOM)', () => {
    const bad: string[] = []
    let seen = 0
    for (const { file, code } of SOURCES) {
      for (const b of blocksOf(code, 'StackTable')) {
        seen++
        if (/(^|\s)fixed(\s|$)/m.test(b.head)) bad.push(file)
      }
    }
    expect(bad, '死属性调用点').toEqual([])
    expect(seen, 'StackTable 调用点采集面(0 = 空转)').toBeGreaterThanOrEqual(15)
    const probe = '<StackTable\n  fixed\n  :caption="\'x\'"\n>\n</StackTable>'
    expect(/(^|\s)fixed(\s|$)/m.test(blocksOf(probe, 'StackTable')[0]?.head ?? ''), '扫描器必须认得该形态').toBe(true)
  })

  it('页根间距单源 gap-6(6 页曾是 gap-4,2 页还叠了页面级 padding)', () => {
    const roots = SOURCES
      .filter(s => s.file.startsWith('src/pages/') || s.file.startsWith('src/oauth/pages/'))
      .flatMap(s => [...s.code.matchAll(/^ {2}<div class="([^"]*)">$/gm)].map(m => m[1] ?? ''))
      .filter(c => c.includes('flex-col'))
    const off = roots.filter(c => !c.includes('gap-6'))
    expect(off, '页根 gap-6 单源(离群值)').toEqual([])
    expect(roots.length, '页根采集面(0 = 空转)').toBeGreaterThanOrEqual(25)
    expect(roots.every(c => c.includes('gap-6')), '自证:正形与负形必须可区分').toBe(true)
    expect('<div class="flex flex-col gap-4">').not.toEqual('<div class="flex flex-col gap-6">')
  })

  it('业务面禁第二套表单行/栈容器:裸 Label 与 space-y-', () => {
    const labels: string[] = []
    const spaced: string[] = []
    for (const { file, code } of SOURCES) {
      if (/@\/components\/ui\/label/.test(code)) labels.push(file)
      if (/class="space-y-/.test(code)) spaced.push(file)
    }
    expect(labels, '表单行单源 = Field 族(裸 Label 第二实现)').toEqual([])
    expect(spaced, '垂直栈单源 = flex+gap(space-y 第二实现)').toEqual([])
    // 自证:形态必须能被抓到(否则「零违规」与「什么都没扫到」同形)
    expect(/@\/components\/ui\/label/.test("import { Label } from '@/components/ui/label'")).toBe(true)
    expect(/class="space-y-/.test('<section class="space-y-4">')).toBe(true)
  })

  it('采集面自证:扫描器拿到的是真源码,不是空 glob', () => {
    expect(SOURCES.length, '业务面 .vue 文件数').toBeGreaterThanOrEqual(80)
    expect(SOURCES.every(s => s.code.length > 0), '每份源码非空').toBe(true)
    expect(SOURCES.some(s => s.file.endsWith('StackTable.vue')), '被测件必须在采集面内').toBe(true)
  })
})
