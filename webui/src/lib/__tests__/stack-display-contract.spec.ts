import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'

/**
 * ASTATINE_V1 D7 / AC-34…AC-36（第八十四次业主令⑦）。
 *
 * 移动端卡片档的根因不是某一列宽度，而是**列角色靠猜**：
 * 首数据列一律当身份头、`.font-mono` 一律当长文本、所有值一律单行省略。
 * 本件把「六页高列数表格 + 八型闭集」钉成可失败判据：
 *   ① 六页每个 `TableHead` 必须显式声明 `data-col-display`（八型之一）；
 *   ② 旧 `data-col-kind="identity"` 身份猜测零命中；
 *   ③ `StackTable` 的缺省 = metric（有标签），且身份只认 display。
 */

const PAGES = [
  'src/pages/console/RoutingGovernancePage.vue',
  'src/pages/console/ConsolePaymentsPage.vue',
  'src/components/app/UsageDailyTable.vue', // DUBNIUM D7:admin 日明细表体上收共享件
  'src/components/console/UsersPanel.vue',
  'src/components/app/WalletTransactionsTable.vue', // UNTRITRIUM 批2 B2:钱包流水表体上收统一件(WalletPage/交易流水 Tab 双宿主)
] as const

const DISPLAYS = new Set([
  'identity', 'metric', 'metric-wide', 'multi', 'mono', 'icon', 'control', 'action',
])

function heads(file: string): string[] {
  const code = readFileSync(resolve(process.cwd(), file), 'utf8')
  return [...code.matchAll(/<TableHead\b[^>]*>/g)].map(m => m[0])
}

describe('ASTATINE_V1 D7 卡片档八型呈现契约', () => {
  it('六页高列数表格的每个 TableHead 都有合法 data-col-display', () => {
    const failures: string[] = []
    let total = 0
    for (const page of PAGES) {
      const all = heads(page)
      expect(all.length, `${page} 采集到 0 个 TableHead（扫描形态失效）`).toBeGreaterThan(0)
      total += all.length
      for (const tag of all) {
        const m = tag.match(/data-col-display="([^"]+)"/)
        if (!m) failures.push(`${page}: 缺 data-col-display → ${tag}`)
        else if (!DISPLAYS.has(m[1]!)) failures.push(`${page}: 非法类型 ${m[1]} → ${tag}`)
      }
    }
    expect(total, '高列数六页 TableHead 下限自证').toBeGreaterThanOrEqual(60)
    expect(failures, failures.join('\n')).toEqual([])
  })

  it('首列猜身份已物理退役：全前端无 data-col-kind="identity"', () => {
    const offenders: string[] = []
    for (const page of PAGES) {
      const code = readFileSync(resolve(process.cwd(), page), 'utf8')
      if (code.includes('data-col-kind="identity"')) offenders.push(page)
    }
    expect(offenders).toEqual([])
  })

  it('secondary 折叠可展开，主屏金额/状态/操作不标 secondary', () => {
    const code = readFileSync(resolve(process.cwd(), 'src/components/app/StackTable.vue'), 'utf8')
    expect(code, '折叠开关').toContain('data-testid="stack-more"')
    expect(code, '展开态属性').toContain('data-show-secondary')
    expect(code, 'secondary 隐藏规则').toContain("[data-col-priority='secondary']")
    expect(code, 'priority 写到单元格').toContain('cell.dataset.colPriority')
    // THORIUM D7:台账表体上收 ModelCallsCard ⇒ secondary 样本锚随载体搬家
    const usage = readFileSync(resolve(process.cwd(), 'src/components/app/ModelCallsCard.vue'), 'utf8')
    expect(usage, '台账含 secondary 样本').toContain('data-col-priority="secondary"')
    expect(usage, '金额恒首屏').not.toMatch(/metrics\.cost[^\n]*data-col-priority="secondary"/)
    expect(usage, '操作恒首屏').not.toMatch(/COL\.action[^\n]*data-col-priority="secondary"/)
  })

  it('StackTable 缺省 = metric（有标签）且身份只认 display', () => {
    const code = readFileSync(resolve(process.cwd(), 'src/components/app/StackTable.vue'), 'utf8')
    expect(code, '八型闭集').toContain("'identity', 'metric', 'metric-wide', 'multi', 'mono', 'icon', 'control', 'action'")
    expect(code, '缺省 metric').toMatch(/return 'metric'/)
    expect(code, '身份只认 display').toContain("displays.indexOf('identity')")
    expect(code, '首列猜测退役').not.toContain('firstDataIndex')
    expect(code, 'mono 猜类退役').not.toContain(':has(.font-mono)')
  })

  it('全站 ≥6 列表：必须有 secondary 折叠（或显式豁免），主操作/金额不得折叠', () => {
    const sources = import.meta.glob<string>('../../**/*.vue', {
      eager: true,
      query: '?raw',
      import: 'default',
    })
    const strip = (src: string): string => src
      .replace(/<!--[\s\S]*?-->/g, '')
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .split('\n')
      .map(line => (/^\s*(\/\/|\*)/.test(line) ? '' : line))
      .join('\n')
    const failures: string[] = []
    let longTables = 0
    let withSecondary = 0
    for (const [file, raw] of Object.entries(sources)) {
      const code = strip(raw)
      let from = 0
      for (;;) {
        const start = code.indexOf('<StackTable', from)
        if (start < 0) break
        const end = code.indexOf('</StackTable>', start)
        const block = code.slice(start, end < 0 ? code.length : end)
        from = (end < 0 ? code.length : end) + 1
        const heads = [...block.matchAll(/<TableHead\b[^>]*>/g)]
        if (heads.length < 6) continue
        longTables += 1
        if (heads.some(([tag]) => tag.includes('data-col-priority="secondary"'))) withSecondary += 1
        else failures.push(`${file} (${heads.length} 列)`)
      }
    }
    expect(longTables, 'StackTable ≥6 列采集下限（0 = 扫描面空转）').toBeGreaterThanOrEqual(15)
    expect(withSecondary, '已声明 secondary 的长表数下限').toBeGreaterThanOrEqual(15)
    expect(failures, `≥6 列表缺 secondary 折叠:\n${failures.join('\n')}`).toEqual([])
  })

  it('secondary 不得落在金额/状态/操作列（摘要优先的硬边界）', () => {
    const sources = import.meta.glob<string>('../../**/*.vue', {
      eager: true,
      query: '?raw',
      import: 'default',
    })
    const forbidden = /\b(?:metrics\.cost|payment\.colAmount|aurum\.wallet\.colAmount|COL\.action|virtualModels\.columnActive|metrics\.status|provider\.status)\b[^\n]*data-col-priority="secondary"|data-col-priority="secondary"[^\n]*\b(?:metrics\.cost|payment\.colAmount|aurum\.wallet\.colAmount|COL\.action|virtualModels\.columnActive|metrics\.status|provider\.status)\b/
    const offenders = Object.entries(sources)
      .filter(([, raw]) => forbidden.test(raw))
      .map(([file]) => file)
    expect(offenders, `金额/状态/操作列被折叠:\n${offenders.join('\n')}`).toEqual([])
  })
})
