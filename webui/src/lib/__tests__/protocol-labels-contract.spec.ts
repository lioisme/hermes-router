/**
 * 协议展示名契约(2026-12-09 业主需求②)。
 *
 * wire 名是 API/DB 契约;用户面必须走 `lib/domain/protocolLabels.ts`。
 * 判据:
 *  ① 已知 wire 名的展示名不是全小写 ASCII(必须有人类可读大小写/空格);
 *  ② 业务 .vue 模板不得把 `protocols` 循环变量直接渲染成文本;
 *  ③ `ProtocolsCard` 不得再持私有展示名映射。
 */
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { dictKeys, type Lang } from '@/locales'
import { PROTOCOL_LABELS, protocolLabel } from '../domain/protocolLabels'

/** 后端网关协议闭集(`GATEWAY_WIRES`)——wire 名的唯一事实源。 */
const GATEWAY_WIRES: string[] = (() => {
  const here = dirname(fileURLToPath(import.meta.url))
  const p = join(here, '..', '..', '..', '..', 'rust', 'interface', 'platform', 'src', 'db', 'settings.rs')
  const src = readFileSync(p, 'utf-8')
  const block = src.match(/pub const GATEWAY_WIRES:[^=]+=\s*\[([\s\S]*?)\];/)?.[1] ?? ''
  return [...block.matchAll(/"([a-z0-9-]+)"/g)].map(m => m[1]!)
})()

const ALL_LANGS: Lang[] = ['zh', 'en', 'ja', 'ko', 'pt']

describe('协议展示名单源', () => {
  it('展示表与后端 GATEWAY_WIRES 闭集逐项相等(漏一项即 wire 名裸出用户面)', () => {
    expect(GATEWAY_WIRES.length, '后端闭集解析失败').toBeGreaterThanOrEqual(7)
    expect(Object.keys(PROTOCOL_LABELS).sort()).toEqual([...GATEWAY_WIRES].sort())
  })

  it('每个 wire 在五语词典都有 protocols.<key> 词条', () => {
    for (const lang of ALL_LANGS) {
      const keys = new Set(dictKeys(lang))
      for (const [wire, key] of Object.entries(PROTOCOL_LABELS)) {
        expect(keys.has(key), `${lang} 缺 ${wire} 的 ${key}`).toBe(true)
      }
    }
  })

  it('已知 wire 名有非全小写的展示名', () => {
    const wires = Object.keys(PROTOCOL_LABELS)
    expect(wires.length, '协议闭集缩水').toBeGreaterThanOrEqual(5)
    for (const wire of wires) {
      const label = protocolLabel(wire)
      expect(label, `${wire} 缺展示名`).not.toBe(wire)
      expect(/[A-Z]|\s/.test(label), `${wire} 展示名仍是全小写:${label}`).toBe(true)
    }
  })

  it('未知 wire 名回落原串(不吞信息)', () => {
    expect(protocolLabel('future-protocol')).toBe('future-protocol')
  })

  it('业务模板不再裸渲染协议循环变量', () => {
    const files = import.meta.glob<string>('../../**/*.vue', {
      eager: true,
      query: '?raw',
      import: 'default',
    })
    const strip = (src: string): string => src
      .replace(/<!--[\s\S]*?-->/g, '')
      .replace(/\/\*[\s\S]*?\*\//g, '')
    const failures: string[] = []
    for (const [file, raw] of Object.entries(files)) {
      const code = strip(raw)
      if (/v-for="p in (?:row|driver)\.protocols"[\s\S]{0,240}?\{\{\s*p\s*\}\}/.test(code)) {
        failures.push(file)
      }
      if (/:label="leg\.protocol(?:\s*\?\?|")/.test(code) && !code.includes('protocolLabel(leg.protocol)')) {
        failures.push(`${file} (landing leg)`)
      }
    }
    expect(failures, `协议 wire 名直出用户面:\n${failures.join('\n')}`).toEqual([])
  })

  it('ProtocolsCard 使用共享展示名', () => {
    const files = import.meta.glob<string>('../../components/console/ProtocolsCard.vue', {
      eager: true,
      query: '?raw',
      import: 'default',
    })
    const code = Object.values(files)[0] ?? ''
    expect(code).toContain("from '@/lib/domain/protocolLabels'")
    expect(code).toContain('protocolLabel(row.wire)')
    expect(code, '私有 DISPLAY 映射回潮').not.toContain('const DISPLAY')
  })
})
