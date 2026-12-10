import { describe, expect, it } from 'vitest'
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import * as components from '../components'
import { BUSINESS_COMPONENTS } from '../components'

/**
 * OPAL_V1 D3(第四十三次业主后令③):组件工厂契约对账 spec(判据:「components.ts
 * 对账 spec」)。三件互证 = 目录清单 ↔ 文件系统 1:1、无 directory 未登记的导入通道、
 * 零孤儿(每业务件 ≥1 消费点)。契约与豁免全部见下,新增/退役业务件只改
 * `lib/components.ts` 与 `RETIRED_EXEMPT`;跑不动 = 契约破裂,不许改测试绕过。
 */

const here = dirname(fileURLToPath(import.meta.url))
const src = join(here, '..', '..')

/** 在册退役件豁免(每项必须写登记批次与退役理由;当前 = 无)。 */
const RETIRED_EXEMPT: Array<{ name: string; why: string }> = []

const walk = (dir: string): string[] =>
  readdirSync(dir).flatMap((f) => {
    const p = join(dir, f)
    return statSync(p).isDirectory() ? walk(p) : [p]
  })

// RUTHERFORDIUM D2(RT-B1):第四域 = OAuth 呈现件(物理在 components/oauth/,域闭包不破)
const REGISTERED_DIRS = ['app', 'console', 'account', 'oauth'] as const
const businessComponents = REGISTERED_DIRS.flatMap(dir =>
  walk(join(src, 'components', dir))
    .filter(p => p.endsWith('.vue') && !p.includes('__tests__'))
    .map(p => relative(join(src, 'components', dir), p).replace(/\\/g, '/')),
).sort()

describe('BUSINESS_COMPONENTS 清单 ↔ 文件系统 1:1', () => {
  it('键集 = components/{app,console,account} 下全部 .vue(IODINE_V1 D8)', () => {
    expect(Object.keys(BUSINESS_COMPONENTS).sort()).toEqual(businessComponents.map((p) => p.replace(/\.vue$/, '')).sort())
  })

  it('每枚清单路径都在位、且落在四域之内(相对路径 src/ 起)', () => {
    for (const [name, path] of Object.entries(BUSINESS_COMPONENTS)) {
      expect(path, `清单路径必须为四域相对路径: ${name}`).toMatch(/^components\/(app|console|account|oauth)\/[A-Za-z][A-Za-z0-9]+\.vue$/)
      expect(existsSync(join(src, path)), `${name} → ${path} 文件缺失`).toBe(true)
    }
  })

  it('导出面 = 清单键(目录有导出、清单无登记 = 目录漂移,反之亦然)', () => {
    for (const name of Object.keys(BUSINESS_COMPONENTS)) {
      expect(components, `清单键 ${name} 无目录导出`).toHaveProperty(name)
    }
    const exported = Object.keys(components).filter((k) => k !== 'default' && k !== 'BUSINESS_COMPONENTS')
    for (const name of exported) {
      expect(BUSINESS_COMPONENTS, `目录导出 ${name} 未登记进清单`).toHaveProperty(name)
    }
  })
})

describe('页面只经目录 import(臂 OP-04 同判据)', () => {
  // OPAL_V1 D3 改判(实施期实测驱动):App.vue 是入口壳而非页面 —— 首帧闭包纪律
  // (IC-03)下入口图挂 barrel 会把 4 枚非纯 SFC 连根拉进出厂 chunk(实测入口闭包
  // 611KB→532KB),故 App.vue 的 ConfirmHost 直引 = 唯一合法例外,由下方
  // 「入口壳例外」describe 钉死「例外恒为此一条」;此处扫描面 = 页面。
  const pageFiles = [
    ...walk(join(src, 'pages')).filter((p) => p.endsWith('.vue')),
    ...walk(join(src, 'oauth', 'pages')).filter((p) => p.endsWith('.vue')),
  ].filter((p) => !p.includes('__tests__'))

  it('pages / oauth-pages 零直连 components/{app,console,account} 路径(禁回潮)', () => {
    const hits: string[] = []
    for (const f of pageFiles) {
      const line = readFileSync(f, 'utf8').split('\n').find((l) => /from '@\/components\/(app|console|account)\//.test(l))
      if (line) hits.push(`${relative(src, f)}: ${line.trim()}`)
    }
    expect(hits, hits.length ? `直连 import 残留:\n${hits.join('\n')}` : '').toEqual([])
  })

  it('页面禁 import 页面(含相对同级 Page;IODINE_V1 D8 令⑦)', () => {
    const hits: string[] = []
    for (const f of pageFiles) {
      for (const line of readFileSync(f, 'utf8').split('\n')) {
        if (/from '(\.\/[^']*Page\.vue|@\/pages\/)/.test(line)) hits.push(`${relative(src, f)}: ${line.trim()}`)
      }
    }
    expect(hits, hits.length ? `页面互相 import 残留:\n${hits.join('\n')}` : '').toEqual([])
  })

  it('页面 import 的业务件名都能在目录导出面找到(消费通道 = 目录)', () => {
    // type 重导出(runtime 不可见)从目录源码里取名字面量
    const dirText = readFileSync(join(src, 'lib', 'components.ts'), 'utf8')
    const typeExports = new Set<string>()
    for (const m of dirText.matchAll(/export type \{([^}]*)\} from/g)) {
      const body = m[1]
      if (body === undefined) continue
      for (const raw of body.split(',')) {
        const name = raw.trim()
        if (name) typeExports.add(name)
      }
    }
    const exported = new Set([...Object.keys(BUSINESS_COMPONENTS), ...Object.keys(components), ...typeExports])
    const misses: string[] = []
    for (const f of pageFiles) {
      const srcText = readFileSync(f, 'utf8')
      for (const m of srcText.matchAll(/import\s*\{([^}]*)\}\s*from\s*'@\/lib\/components'/g)) {
        const body = m[1]
        if (body === undefined) continue
        for (const raw of body.split(',')) {
          const name = raw.trim().replace(/^type\s+/, '')
          if (!name) continue
          if (!exported.has(name)) misses.push(`${relative(src, f)}: ${name}`)
        }
      }
    }
    expect(misses, misses.length ? `页面消费了目录未导出名:\n${misses.join('\n')}` : '').toEqual([])
  })
})

describe('入口壳例外(OPAL_V1 D3 改判)', () => {
  // App.vue 的 ConfirmHost 直引 = 唯一合法例外:入口图挂 barrel 会把非纯 SFC 连根
  // 拉进出厂 chunk(IC-03 首帧闭包纪律,实测 611KB→532KB)。例外必须恒为这条且只有
  // 这条 —— 第二条直引 = 回潮(与审计臂 OP-04b'/' 同判据)。
  it('App.vue 直引业务组件恒为 ConfirmHost 单条(禁第二条回潮)', () => {
    const appText = readFileSync(join(src, 'App.vue'), 'utf8')
    const direct = [...appText.matchAll(/from\s*['"]@\/components\/app\/[^'"]+['"]/g)].map((m) => m[0])
    expect(direct, direct.length ? `入口壳直引业务组件:\n${direct.join('\n')}` : '').toEqual(["from '@/components/app/ConfirmHost.vue'"])
  })
})

describe('零孤儿(每业务件 ≥1 消费点)', () => {
  const allTexts = new Map<string, string>()
  for (const f of walk(src)) {
    if (!/\.(vue|ts)$/.test(f)) continue
    if (!f.includes('__tests__') && f.endsWith('.spec.ts')) continue
    if (!f.includes('__tests__') && f.endsWith('.test.ts')) continue
    allTexts.set(relative(src, f).replace(/\\/g, '/'), readFileSync(f, 'utf8'))
  }
  const isConsumer = (name: string, text: string): boolean => {
    // 直连路径(含相对 `./X.vue` / `../app/X.vue`,组件互引与测试挂载都算消费)
    if (new RegExp(`from\\s*['"][^'"]*\\/${name}\\.vue['"]`).test(text)) return true
    // 目录通道(页面经 lib/components 消费)
    return new RegExp(`import\\s*\\{[^}]*\\b${name}\\b[^}]*\\}\\s*from\\s*'@\\/lib\\/components'`).test(text)
  }
  it('每件至少 1 个消费点(自身文件与目录本体不算)', () => {
    const orphans: string[] = []
    for (const name of Object.keys(BUSINESS_COMPONENTS)) {
      const own = BUSINESS_COMPONENTS[name]
      const consumers = [...allTexts.entries()].filter(([p, t]) => p !== own && p !== 'lib/components.ts' && isConsumer(name, t))
      if (consumers.length === 0 && !RETIRED_EXEMPT.some((r) => r.name === name)) {
        orphans.push(name)
      }
    }
    expect(orphans, orphans.length ? `孤儿业务件(零消费点):\n${orphans.join('\n')}\n退役请登记 RETIRED_EXEMPT` : '').toEqual([])
  })
})