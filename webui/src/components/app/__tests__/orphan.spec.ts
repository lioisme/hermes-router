import { describe, expect, it } from 'vitest'

/**
 * OBSIDIAN_V2 D10(要求⑪):业务件零孤儿判据 + STACK_V1 W2 的注册表件判据(见下)。
 *
 * 判据 = **有没有被消费**(不是组件名出现与否的空转 grep)。
 * 业务面 `components/app/**` 逐件判;`components/ui/**` 逐**件目录**判(理由见第二节头注)。
 */
const appComponents = Object.keys(import.meta.glob('../*.vue'))
const sources = import.meta.glob('../../../**/*.{vue,ts}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>

/** 组件自身与单测面不计为消费者。 */
const business = Object.entries(sources).filter(
  ([path]) => !path.includes('__tests__') && !path.endsWith('.spec.ts'),
)

function imported(name: string): boolean {
  return business.some(([path, text]) => {
    if (path.endsWith(`/${name}`)) return false
    return text.includes(`@/components/app/${name}`) || text.includes(`./${name}`)
  })
}

describe('业务件孤儿判定(D10)', () => {
  it('扫描面非空(glob 失配会让本令静默失效)', () => {
    expect(appComponents.length).toBeGreaterThanOrEqual(8)
    expect(business.length).toBeGreaterThan(20)
  })

  it('判据可触达:在册件必然「被 import 或非零消费」二值可判', () => {
    expect(imported('PagerBar.vue')).toBe(true)
    expect(imported('NoSuchComponent.vue')).toBe(false)
  })

  it('components/app 每件至少被一处业务源码消费', () => {
    const orphans = appComponents
      .map(p => p.split('/').pop()!)
      .filter(name => !imported(name))
    expect(orphans, `零消费业务件(要么接上、要么删除):\n${orphans.join('\n')}`).toEqual([])
  })
})

/**
 * STACK_V1 OR-01/02/03:注册表副本(`components/ui/**`)的孤儿判据 = **件目录级**。
 *
 * 判据为什么不落到单文件:官方一个注册表件常含 8–20 枚文件(`calendar/*` 含格、行、
 * 头按钮等),本站只组合其中一部分 —— 逐文件「未用即删」会把官方件拆成残件,
 * 下次 `shadcn add` 又整体落盘 ⇒ 门禁与所有权模型互相抖动(旧注记排除 ui 层的理由即此)。
 * 真正的孤儿信号是「**整件从未被任何文件 import**」= `ui/item` 的形态(已删,见 EXCEPTIONS R-30)。
 *
 * 「件外」含 ui→ui:`ui/sheet` 只被 `ui/sidebar` 用、`ui/toggle` 只被 `ui/toggle-group` 用
 * ⇒ 属**传递依赖**,判真(否则每次扫描都误报,见 OR-03 的在册要求)。
 */
const uiFolders = [...new Set(
  Object.keys(import.meta.glob('../../../components/ui/*/*.vue')).map(p => p.replace(/\/[^/]+$/, '')),
)]

/** 该件目录是否被「目录外」的任一源码引用(`@/components/ui/x` 或相对路径)。 */
function folderConsumed(folder: string): boolean {
  const tail = folder.replace(/^.+\/ui\//, '')
  return Object.entries(sources).some(([p, text]) => {
    if (p.includes('__tests__')) return false
    if (p.startsWith(`${folder}/`)) return false
    return new RegExp(`components/ui/${tail}['"/]`).test(text) || new RegExp(`\\.\\./${tail}['"/]`).test(text)
  })
}

/**
 * OSMIUM_V1 D4(业主要求④「禁孤儿组件」的**非组件面**延伸):`lib/`、`composables/`、
 * `api/endpoints/`、以及 `components/` 下除 app/ui 外的业务子目录。
 *
 * 旧口径只看 `components/app/**` ⇒ 「写了没人读的模块」这一整类不可见
 * (与 V57「配置面无消费方字段禁令」同型,只是载体从表单字段换成了模块)。
 *
 * **在册例外 = 门禁侧契约表**:`lib/metrics.ts` 是「表格列序 / 指标档」的**登记面**,
 * 消费者 = 判它的那套 spec(`lib/__tests__/metrics.spec.ts` 等),运行期零 import 是设计而非腐化。
 * 例外必须具名 + 带理由,禁整目录豁免(那等于把判据关掉)。
 */
// `lib/urlPolicy.ts` 同族(VANADIUM_V1 D5/V115):URL 形态的**登记面**,
// 消费者 = 判它的 url-shape.spec;运行期零 import 是设计。
// `lib/urlPolicy.ts` 同族(VANADIUM_V1 D5/V115):URL 形态的**登记面**,
// 消费者 = 判它的 url-shape.spec;运行期零 import 是设计。
// `lib/formFields.ts` 同族(TERBIUM_V1 D4,第六十三次业主令⑬):编辑表单字段序的
// **登记面**,消费者 = 判它的 formFields.spec;运行期零 import 是设计(生产字段序由
// 约束侧 spec 强制,与 metrics.ts 同律)。
const GATE_SIDE_REGISTRIES = new Set(['metrics.ts', 'urlPolicy.ts', 'formFields.ts'])

// `import.meta.glob` 只吃字面量(Vite 编译期展开),故四路并列,不得由数组拼路径。
const moduleFiles = [...new Set([
  ...Object.keys(import.meta.glob('../../../lib/*.ts')),
  ...Object.keys(import.meta.glob('../../../composables/*.ts')),
  ...Object.keys(import.meta.glob('../../../api/endpoints/*.ts')),
  ...Object.keys(import.meta.glob('../../../components/{console,account,oauth,layout}/*.vue')),
])]

/** 模块是否被业务源码引用。**两形都要认**:`from '…'` 与路由级懒载 `() => import('…')`
 *  (只认前者会把 `router/index.ts` 里的 AppShell 判成孤儿 —— 首跑实踩);
 *  `.vue` 可选后缀同理:装配根与路由一律写全扩展名,漏它整片误判。 */
function moduleConsumed(file: string): boolean {
  const name = file.split('/').pop()!.replace(/\.(ts|vue)$/, '')
  const re = new RegExp(`(?:from|import)\\s*\\(?\\s*['"][^'"]*/?${name}(\\.vue)?['"]`)
  return business.some(([p, text]) => p !== file && re.test(text))
}

describe('非组件面零孤儿(OSMIUM D4)', () => {
  it('扫描面非空且判据可触达(命中下限 + 正/负控)', () => {
    expect(moduleFiles.length).toBeGreaterThanOrEqual(30)
    const useAsync = moduleFiles.find(f => f.endsWith('/useAsyncData.ts'))
    expect(useAsync, '夹具:useAsyncData 必须在扫描域内').toBeTruthy()
    expect(moduleConsumed(useAsync!), '全站都在用的 useAsyncData 必须判真').toBe(true)
    expect(moduleConsumed('../../../lib/zzz-not-a-real-module.ts'), '不存在的模块必须判假').toBe(false)
  })

  it('lib/composables/api/业务子目录 零生产孤儿', () => {
    const orphans = moduleFiles
      .filter(f => !f.endsWith('.d.ts'))
      .filter(f => !GATE_SIDE_REGISTRIES.has(f.split('/').pop()!))
      .filter(f => !moduleConsumed(f))
      .map(f => f.replace(/^.*\/src\//, ''))
    expect(orphans, `生产零消费者的模块(要么接上、要么整件删除并同步判据):\n${orphans.join('\n')}`).toEqual([])
  })
})
describe('注册表件零孤儿(STACK_V1 OR-01/02/03)', () => {
  it('扫描面非空(glob 失配 = 本条静默失效)', () => {
    expect(uiFolders.length).toBeGreaterThanOrEqual(40)
  })

  it('判据可触达:在用件判真、传递依赖判真、不存在件判假', () => {
    const has = (n: string) => folderConsumed(`src/components/ui/${n}`)
    expect(has('button'), '夹具:全站都在用的 button 必须判真').toBe(true)
    // 传递依赖(只被别的 ui 件用)必须判真 —— 否则 OR-03 要求的「误报」回来了
    expect(has('sheet'), 'ui/sheet 由 ui/sidebar 消费 = 合法传递依赖').toBe(true)
    expect(has('zzz-not-a-real-primitive'), '不存在的件必须判假(判据不能恒真)').toBe(false)
  })

  it('每个 ui 件目录都被目录外引用', () => {
    const orphans = uiFolders.filter(f => !folderConsumed(f)).map(f => f.replace(/.+\/ui\//, 'ui/'))
    expect(orphans, `零消费注册表件(要么接上、要么删除并同步 EXCEPTIONS):\n${orphans.join('\n')}`).toEqual([])
  })
})
