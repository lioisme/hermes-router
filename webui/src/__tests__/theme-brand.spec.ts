import { describe, expect, it } from 'vitest'

/**
 * CHROMA_V1 D7(业主要求⑦「品牌色用 Rust 经典配色,使用要克制」)—— 可检查的克制。
 *
 * 本用例只管**它能真看到的**那半:模板/源码里的颜色消费面。
 *  「克制」若只是形容词就永远无法验收 ⇒ 判据 = 消费面白名单(集合比对,非阈值)。
 *  令牌定义本身(`assets/index.css` 的 `--brand*` 与「主色/图表色未被品牌翻新」)
 *  不经 css 文本正则(Vite 的 glob 不采 `.css`/`public/` 原文,实测空集),
 *  而由 e2e `v04-brand` 在**真渲染**上量计算样式 —— 那才是业主看到的形态。
 *
 * 顺带把 AURORA D7「调色板清扫归零」从声明升级为门禁:业务面 class 里
 * 禁十六进制色与 Tailwind 调色板类(旧形态只有文档在说,没有东西会红)。
 */
const SOURCES = import.meta.glob<string>([
  '../{pages,components,oauth,lib,composables,stores}/**/*.{vue,ts}',
  '!**/__tests__/**',
], { eager: true, query: '?raw', import: 'default' })

/** 品牌类(`-brand` / `-brand-ink`,含 α 后缀)。 */
const BRAND_CLASS = /\b(?:bg|text|border|fill|stroke|ring)-brand(?:-ink)?(?:\/\d+)?\b/g
/** AURORA D7 语义令牌之外的调色板类(禁;`--success/warning/info` 与品牌令牌才是合法色源)。 */
const PALETTE_CLASS = /\b(?:bg|text|border|fill|stroke|ring)-(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\d{2,3}\b/g
const HEX_CLASS = /(?:^|\s)(?:bg|text|border|fill|stroke|ring)-\[#/

/**
 * 品牌类令牌消费的**登记面**(IRIDIUM D4 / 不变量 V43,修订 CHROMA V42「克制令」)。
 *
 * 本表只登记「业务代码里直接写 `bg-brand/…` 这类品牌令牌」的落点。
 * V43 把品牌接入**动作与选中身份**,但那是经 `--primary` 的令牌间接层一次性完成的
 * (按钮/开关/复选/选中态全部吃 `--primary`)⇒ 业务面**不需要**新增任何品牌类,
 * 本表因此不扩张;「何处该用 / 何处禁用」两表在任务书 §3-B,机检面分工:
 *  · 本件 = 业务面品牌类不得越过登记位(防散点硬刷品牌);
 *  · `CB-07*`(双审计脚本)= `--primary` 必须指品牌、语义色与 `--chart-*` 必须不指;
 *  · e2e `v04-brand` = 计算值实测(字符串 forbid 挡不住 `oklch(from var(--brand) …)` 绕行)。
 *
 * 令牌定义位(`assets/index.css`)不在本扫描面内(见文件头)。
 */
const BRAND_CONSUMERS: Array<{ suffix: string, reason: string }> = [
  { suffix: 'lib/domain/activity.ts', reason: '① 活跃度五档阶梯(业主点名示例:「活跃度的色块可以是品牌色」;暗档提亮是 α 阶梯的物理约束,见 index.css)' },
]

const entries = Object.entries(SOURCES)

describe('品牌色克制消费(CHROMA D7)', () => {
  it('扫描器自证:采集面非空', () => {
    expect(entries.length, '业务源码采集数').toBeGreaterThanOrEqual(60)
  })

  it('消费面白名单:品牌类只准出现在登记位', () => {
    const offenders: string[] = []
    let hits = 0
    for (const [key, code] of entries) {
      // glob 键是相对本文件的路径(`../lib/activity.ts`)⇒ 归一为仓库内相对路径再比
      const norm = key.replace(/^(?:\.\.\/)+/, '')
      const found = code.match(BRAND_CLASS) ?? []
      hits += found.length
      if (found.length > 0 && !BRAND_CONSUMERS.some(c => norm.endsWith(c.suffix))) {
        offenders.push(`${norm} → ${[...new Set(found)].join(', ')}`)
      }
    }
    expect(hits, '白名单内至少该有活跃度阶梯在用品牌色(0 = 本用例空转)').toBeGreaterThan(0)
    expect(offenders.sort(), `品牌色越界消费面:\n${offenders.join('\n')}`).toEqual([])
  })

  it('AURORA D7 令机器化:业务面 class 零十六进制色与调色板类', () => {
    const hex: string[] = []
    const palette: string[] = []
    for (const [key, code] of entries) {
      for (const m of code.matchAll(/class="([^"]*)"/g)) {
        const v = m[1] ?? ''
        if (HEX_CLASS.test(v)) hex.push(`${key}: ${v}`)
        const hits = v.match(PALETTE_CLASS)
        if (hits) palette.push(`${key}: ${hits.join(', ')}`)
      }
    }
    expect(hex, `硬编码十六进制色(应改令牌):\n${hex.join('\n')}`).toEqual([])
    expect(palette, `Tailwind 调色板类(应改语义/品牌令牌):\n${palette.join('\n')}`).toEqual([])
  })
})
