import { readdirSync, readFileSync } from 'node:fs'
import path from 'node:path'
import { describe, expect, it } from 'vitest'

/**
 * STACK_V1 RT-02(宪法④;vue-router 官方 Augment RouterMeta 轨)的行为面判据。
 *
 * 三件事分别对应三种「写了没人发现」的失效形态:
 *  ① 读侧禁再就地断言 meta 形状(旧形态把「这张表的键与形状」抄第二份,写错键名无人拦);
 *  ② **声明面与写入面必须逐键相等**(多一枚 = 增强里有键而路由表不写;少一枚 = 路由表写了
 *     但没登记 ⇒ 正是 `shell`/`hidden` 那 20 枚零读取者键的成形机制);
 *  ③ **每枚键必须有 `router/` 之外的读取者**(V57「配置面无消费方字段禁令」在路由面的同型)。
 * ②③ 是计数类判据 ⇒ 落 vitest 不落 shell 臂(二值臂只判「字面量出现过」)。
 *
 * **为什么走 `node:fs` 逐文件读,而不是 `import.meta.glob(..., { query: '?raw' })`**:
 * 本令要看的是**类型层文本**(`interface RouteMeta { x?: T }` 与 `as { … }` 断言)。
 * 首版确实用 glob 写,而它把**声明面读成 0 枚**(键名前缀随 glob 根而变,`../meta.ts`
 * 这种取法没命中 ⇒ 「增强没登记」恒红,红理由是「看不见」不是「有问题」)。fs 版给出
 * 绝对路径,扫描域还能自己证规模(`production.length > 200`),故取后者。
 * `side-effect-sources.spec.ts` 扫的是运行时字面量,那里用 glob 是合适的 —— 别照搬到类型判据上。
 * **扫描类判据的第一义务 = 确认自己看得见**,所以本文件另立「扫描域非空」与「判据可触达」两支:
 * 看不见时立刻红,而不是把「零命中」读成「零违规」。
 */

const SRC_ROOT = `${path.resolve(import.meta.dirname, '../../').replace(/\\/g, '/')}/`
const ROUTER_TABLE = `${SRC_ROOT}router/index.ts`
const META_DECL = `${SRC_ROOT}router/meta.ts`

function walk(dir: string): string[] {
  const base = dir.endsWith('/') ? dir : `${dir}/`
  const out: string[] = []
  for (const entry of readdirSync(base, { withFileTypes: true })) {
    const p = `${base}${entry.name}`
    if (entry.isDirectory())
      out.push(...walk(p))
    else if (/\.vue$|\.ts$/.test(entry.name))
      out.push(p)
  }
  return out
}

const sources = new Map(walk(SRC_ROOT).map(p => [p, readFileSync(p, 'utf8')]))

/** 生产源码:排除测试面与本令的两个扫描对象(它们各自是「写侧」与「声明侧」) */
const production = [...sources.entries()]
  .filter(([p]) => !p.includes('__tests__') && !p.endsWith('.spec.ts'))
  .filter(([p]) => p !== ROUTER_TABLE && p !== META_DECL)

function read(pathname: string): string {
  const text = sources.get(pathname)
  expect(text, `扫描域缺文件(${pathname})= 扫描面失配,本令会静默失效`).toBeTruthy()
  return text ?? ''
}

/**
 * 路由表实际写入的 meta 键。先剥掉括号内内容:动态 `titleKey` 的形参标注
 * `(params: RouteLocationNormalized['params'])` 里的冒号会把 `params` 冒充成一枚键
 * (本批实踩 ⇒ ② 恒红,红的原因是「读错」不是「有问题」)。
 */
function writtenKeys(): Set<string> {
  const out = new Set<string>()
  for (const block of read(ROUTER_TABLE).matchAll(/meta:\s*\{([\s\S]*?)\}/g)) {
    const body = (block[1] ?? '').replace(/\([^()]*\)/g, '')
    for (const key of body.matchAll(/([A-Za-z_]\w*)\s*:/g)) out.add(key[1]!)
  }
  return out
}

/** `router/meta.ts` 里 RouteMeta 增强声明的键 */
function declaredKeys(): Set<string> {
  const body = /interface RouteMeta\s*\{([\s\S]*?)\n\s*\}/.exec(read(META_DECL))?.[1] ?? ''
  return new Set([...body.matchAll(/^\s+([A-Za-z_]\w*)\?:/gm)].map(m => m[1]!))
}

/**
 * 这枚键的读取处。合法形状只有两种,且必须**邻接** meta:
 * ① 属性读 `to.meta.x` / `route.meta?.x`;② 从 meta 解构 `const { a, b } = to.meta`。
 * 「整份文件出现过该词」的粗代理不可用 —— `hidden` 会以 Tailwind class(`hidden
 * lg:table-cell`)的形态在含 `.meta` 的组件里命中,把死键读成活键(本批实踩)。
 */
function consumersOf(key: string): string[] {
  const propRead = new RegExp(`\\.meta\\??\\.${key}\\b`)
  const named = new RegExp(`\\b${key}\\b`)
  return production
    .filter(([, text]) => propRead.test(text)
      || [...text.matchAll(/const\s*\{([^}]*)\}\s*=\s*[\w.]*meta\b/g)]
        .some(m => named.test(m[1] ?? '')))
    .map(([p]) => p.slice(SRC_ROOT.length))
}

describe('RouteMeta 增强单源(RT-02)', () => {
  it('扫描域非空(扫描面失配会让本令恒绿)', () => {
    expect(writtenKeys().size).toBeGreaterThanOrEqual(4)
    expect(declaredKeys().size).toBeGreaterThanOrEqual(4)
    expect(production.length).toBeGreaterThan(200)
  })

  it('读侧零就地断言:meta 形状只在增强里声明一次', () => {
    const cast = production
      .filter(([, text]) => /\bmeta\s+as\s*\{/.test(text))
      .map(([p]) => p.slice(SRC_ROOT.length))
    expect(cast, `仍把 meta 形状抄第二份:\n${cast.join('\n')}`).toEqual([])
  })

  it('声明面与写入面逐键相等(多一枚少一枚都红)', () => {
    const written = writtenKeys()
    const declared = declaredKeys()
    expect([...declared].filter(k => !written.has(k)), '增强里有、路由表不写的键(死声明)').toEqual([])
    expect([...written].filter(k => !declared.has(k)), '路由表写了、增强没登记(逃逸)').toEqual([])
  })

  it('每枚登记的键都有 router/ 之外的读取者(V57 同型)', () => {
    const unread = [...declaredKeys()].filter(k => consumersOf(k).length === 0)
    expect(unread, `零读取者的 meta 键(接上读取者或删掉):\n${unread.join('\n')}`).toEqual([])
  })

  it('判据可触达:死键读成零消费者、活键读得出消费者(本案负控)', () => {
    expect(consumersOf('shell'), 'shell 已由本批删除,写回也必须判为无人读').toEqual([])
    expect(consumersOf('hidden')).toEqual([])
    expect(consumersOf('requiresAdmin').length).toBeGreaterThan(0)
    expect(consumersOf('titleKey').length).toBeGreaterThan(0)
  })
})
