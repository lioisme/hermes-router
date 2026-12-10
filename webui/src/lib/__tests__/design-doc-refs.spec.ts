import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import path from 'node:path'

/**
 * STACK_V1 HS-02 的第二半判据:**设计文档引用的令牌名,仓内必须有声明位**。
 *
 * HS-02 把 `docs/DESIGN.md` 从「抄了 26 枚十六进制 + 一堆 px」改成「只引用令牌名」。
 * 但引用形态本身可能指向一个**已经不存在**的名字 —— 那比复述色值更坏:看着像单源,
 * 实际是断链(本仓同类事故:`index.css:275` 曾引用不存在的 `radio-group-item`、
 * `.cn-font-heading` 挂了 8 处而该工具类全站未定义)。故这条把「引用 ⇔ 声明」对账。
 *
 * 声明面 = `src/**` 的 .vue/.ts/.css 原文(令牌可能声明在 index.css,也可能由 TS 常量
 * 写进内联样式,如 `--sidebar-width` / `--header-height` 在 `AppShell.vue` 的 style 绑定)。
 */
const DOC = path.resolve(import.meta.dirname, '../../../../docs/DESIGN.md')
const doc = readFileSync(DOC, 'utf8')

const SOURCES = Object.entries(import.meta.glob<string>('../../**/*.{vue,ts}', {
  query: '?raw',
  import: 'default',
  eager: true,
})).filter(([file]) => !file.includes('__tests__') && !file.endsWith('.spec.ts'))

/**
 * CSS 必须单独用 fs 读:`import.meta.glob(..., {query:'?raw'})` **采不到 .css 原文**
 * (CHROMA_V1 在册事实,本仓已栽过一次)。而令牌的主要声明位恰恰是 index.css。
 */
const CSS_FILES = ['src/assets/index.css']
  .map(rel => readFileSync(path.resolve(import.meta.dirname, '../../..', rel), 'utf8'))

const DECLARE_FACE = [...SOURCES.map(([, code]) => code), ...CSS_FILES]

/**
 * 豁免表:文档里合法出现、但仓内**不该有**声明位的名。每条必须写理由。
 *
 * **空表 = 当前零豁免**,而且这本来就是正解方向:权威文档提到一枚已退役的令牌名,
 * 那本身就是漂移的一种(读的人以为它还在),改文档比加豁免对。附带一条现实约束 ——
 * `src/**` 全境有条 forbid 臂盯着那枚退役令牌,豁免表里写出它的字面量会先把自家源码判红
 * (本批实踩:「在册说明与被扫字面量共词」的第 N 次现形)。
 */
const ALLOW_UNDECLARED: Array<{ name: string, why: string }> = []

const referenced = [...new Set([...doc.matchAll(/--([a-z][a-z0-9-]*)/g)].map(m => `--${m[1]}`))]

describe('设计文档的令牌引用对账 (HS-02)', () => {
  it('扫描面非空(读不到文档或源码 = 本令空转)', () => {
    expect(doc.length).toBeGreaterThan(4000)
    expect(DECLARE_FACE.length).toBeGreaterThan(150)
    // 文档现引 40+ 枚令牌名;掉到个位数说明引用形态被改回去了(退回复述值 = HS-02 回归)
    expect(referenced.length).toBeGreaterThanOrEqual(30)
  })

  it('每个引用名都能在仓内找到声明位', () => {
    const missing = referenced.filter(name => !ALLOW_UNDECLARED.some(a => a.name === name))
      .filter(name => !DECLARE_FACE.some(code => code.includes(name)))
    expect(missing, `文档引用了仓内不存在的令牌名(断链): ${missing.join(', ')}`).toHaveLength(0)
  })

  it('豁免表不自转:在册的名必须真的在文档里且仓内无声明', () => {
    for (const a of ALLOW_UNDECLARED) {
      expect(doc, `豁免项 ${a.name} 已不在文档中 ⇒ 该删`).toContain(a.name)
      expect(DECLARE_FACE.some(code => code.includes(a.name)), `豁免项 ${a.name} 其实有声明位 ⇒ 该删`).toBe(false)
    }
  })

  it('文档不再复述十六进制色值(与臂 HS-02a 同一判据的仓内视角)', () => {
    const hexes = [...doc.matchAll(/#[0-9a-fA-F]{6}\b/g)].map(m => m[0])
    expect(hexes, `文档里出现色值复述: ${hexes.join(', ')}`).toHaveLength(0)
  })
})
