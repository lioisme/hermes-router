import { describe, expect, it } from 'vitest'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

/**
 * STACK_V1 HS-08：计时器 / 观测器 / 监听 / Web Storage 四类副作用必须「单源或在册」。
 *
 * 判的不是「有没有用 setTimeout」——那是空转判据。判的是**每一条现存站点都带清理证据**：
 *  ① 存储：`localStorage.` / `sessionStorage.` 只准出现在 `lib/storage.ts`
 *     (隐私模式下 setItem 会抛,守卫只能有一处;此前五处直用里三处没包 try/catch)。
 *  ② 计时器：一律 `useTimeoutFn` / `useCountdown`(随作用域停表)。仍手搓的四处
 *     逐个在册,并写明**为什么不是漏**(有的自带 teardown、有的 setTimeout(0) 是宏任务让位)。
 *  ③④ 观测器与监听：在册同理。
 *
 * 注册表是双向断言:多一处 ⇒ 红(新站点没登记),少一处 ⇒ 也红(站点已删而账还挂着,
 * 与本仓「门禁随载体搬家」同一条纪律)。豁免理由必须是**可核对的事实**,不是"这里没事"。
 */
const SOURCES = Object.entries(import.meta.glob<string>(
  ['../../{api,components,composables,lib,oauth,pages,stores}/**/*.{ts,vue}', '../../main.ts'],
  { query: '?raw', import: 'default', eager: true },
)).filter(([file]) => !file.includes('__tests__') && !file.endsWith('.spec.ts'))

/**
 * 归一路径尾(`components/app/AppTooltip.vue` 形态)。
 * glob 的键是**相对本 spec 文件**的路径,同目录族的会被折叠成 `../storage.ts` ——
 * 数前缀/找目录名两种写法都会漂(Vite 的 brace 展开还丢过 `components/` 段,已在册)。
 * 故走文件系统解析后再截 `/src/` 之后:与键形态彻底解耦。
 */
const SELF_DIR = path.dirname(fileURLToPath(import.meta.url))
function tailOf(file: string): string {
  const abs = path.resolve(SELF_DIR, file).replace(/\\/g, '/')
  const i = abs.lastIndexOf('/src/')
  return i < 0 ? (abs.split('/').pop() ?? file) : abs.slice(i + 5)
}

const PATTERNS = {
  timeout: /setTimeout\(/g,
  interval: /setInterval\(/g,
  resizeObserver: /new ResizeObserver/g,
  mutationObserver: /new MutationObserver/g,
  listener: /addEventListener\(/g,
  storage: /localStorage\.|sessionStorage\./g,
} as const

type PatternKey = keyof typeof PATTERNS

/** 在册站点:文件 + 类别 + 条数 + **可核对的理由**。 */
const REGISTERED: Array<{ file: string, kind: PatternKey, count: number, why: string }> = [
  { file: 'lib/storage.ts', kind: 'storage', count: 7, why: '唯一触碰位:守卫(try/catch)与记住我双轨策略都只写在这里' },
  { file: 'composables/useCountdown.ts', kind: 'interval', count: 1, why: '全站唯一计时器实现(V60);其它页面/组件禁自持 setInterval' },
  {
    file: 'components/app/AppTooltip.vue',
    kind: 'listener',
    count: 2,
    why: '触屏档(R-7 登记件):监听只在 tapped 打开期挂,close 与 onBeforeUnmount 各解一次 —— 不是裸挂',
  },
  {
    file: 'components/app/AppTooltip.vue',
    kind: 'timeout',
    count: 1,
    why: '2.5s 自动关表:随 teardown() 清,且 teardown 在 onBeforeUnmount 里再兜一次',
  },
  { file: 'components/app/LoadingOverlay.vue', kind: 'timeout', count: 1, why: '250ms 延迟浮现是官方形态;watch 两分支都 clearTimeout,另有 onBeforeUnmount' },
  {
    file: 'components/console/DataMaintenanceCard.vue',
    kind: 'timeout',
    count: 2,
    why: 'T7 归档下载:①对象 URL 在触发点击后的下一拍释放(不占用组件状态);②批量下载逐文件 300ms 节流(用户手势链,不持有组件状态,无需 teardown)',
  },
  { file: 'components/layout/ActivityDock.vue', kind: 'interval', count: 1, why: 'Activity popup clock ticker; onBeforeUnmount clears it' },
  { file: 'components/layout/ActivityDock.vue', kind: 'listener', count: 1, why: 'visibilitychange refreshes popup state; onBeforeUnmount removes it' },
  {
    file: 'components/app/UptimeBars.vue',
    kind: 'timeout',
    count: 1,
    why: 'AMERICIUM D7(令⑦):共享浮层离区宽限(120ms,lib/float.ts 单源);cancelClear/onBeforeUnmount 双清,窗内进入下一桶即取消',
  },
  {
    file: 'components/app/ActivityHeatmap.vue',
    kind: 'timeout',
    count: 1,
    why: 'AMERICIUM D7(令⑦)共享浮层离区宽限(120ms,lib/float.ts 单源),cancelClear/onBeforeUnmount 双清。MENDELEVIUM_V1 D4(令⑦):原门帧调度兜底与 10s 错误态计时器随判据迁移到 `composables/useRevealGate.ts`(单源),本件计数 3→1',
  },
  {
    file: 'composables/useRevealGate.ts',
    kind: 'timeout',
    count: 2,
    why: 'MENDELEVIUM_V1 D4(令⑦)一体呈现门单源:①帧调度兜底(rAF 优先,无 rAF 环境 setTimeout(16))—— cancelFrame 在揭示回调与 onBeforeUnmount 清零;②10s 未就绪显式错误态计时器 —— armFailTimer 重入先 clear,retry 重臂,onBeforeUnmount 再清',
  },
  { file: 'components/app/TruncatedText.vue', kind: 'timeout', count: 1, why: 'OSMIUM D1(V64):尺寸抖动的去抖窗(单枚模块级 timer, flush 内置 null 并清空待测集);静默常量单源 lib/float.ts' },
  { file: 'composables/useConfirm.ts', kind: 'timeout', count: 2, why: '①setTimeout(…, 0) 不是延时,是脱离「菜单关闭事件吞掉同一轮 open」竞态的宏任务让位(HARDEN T5.2);②关闭动画后 250ms 归还焦点(程序化 AlertDialog 无触发器,开框前同步记录 opener)' },
  { file: 'components/app/TruncatedText.vue', kind: 'resizeObserver', count: 1, why: '模块级**单例** + WeakMap 分发(V60:旧形态每格一枚,100 行 ≈400 实例)' },
  // NICKEL_V1 D4:旧 `timeout`(220ms 尾部防抖)与 `listener`(文档级 transitionend 前导提交,
  // 判据结构上不命中 —— 侧栏过渡目标是兄弟节点,在册 V-008)两站点**物理删除**;
  // 现策略 = rAF 合并 + 静默窗(32ms),无计时器、无监听 ⇒ 本表两行随之撤销(双向断言「少一处也红」)。
  { file: 'components/app/ChartViewport.vue', kind: 'resizeObserver', count: 1, why: 'SILICON_V1 D1 观察**父元素**宽(量自身会自锁:自己钉住的宽 = 自己读到的宽);提交策略 = rAF 合并 + 静默窗(NICKEL_V1 D4),onBeforeUnmount disconnect + cancelAnimationFrame' },
  { file: 'components/app/ActivityHeatmap.vue', kind: 'listener', count: 1, why: 'SILICON_V1 D1 共享浮层的触屏「点外关」:仅在浮层开启且指针为 touch 时挂,watch 与 onBeforeUnmount 两处解绑' },
  { file: 'components/app/StackTable.vue', kind: 'mutationObserver', count: 2, why: '表头/表体分档观察(R-8 登记件);onBeforeUnmount 两个都 disconnect' },
  {
    file: 'components/app/StackTable.vue',
    kind: 'timeout',
    count: 1,
    why: '宽度过渡落定 60ms 静默窗:每次 resize 重置,onBeforeUnmount 清零;过渡帧零 JS 写入/零布局读(避免 1000 格逐帧强制重排)',
  },
  {
    file: 'components/app/StackTable.vue',
    kind: 'resizeObserver',
    count: 1,
    why: 'LUTETIUM_V2 D7(令⑪/审计 LU-41)+FERRUM_V1 D1(令①):跨 46rem 档位切换时重建 td[data-col-*](卡片档与表格档的列标签/对齐不可滞留);宽度变化/档位翻转均在稳定 60ms 后一次 syncColumns(false)(过渡帧零 JS 写入/零布局读)。观察宿主自身,onBeforeUnmount disconnect',
  },
  { file: 'main.ts', kind: 'listener', count: 2, why: '应用 bootstrap:全局错误腿(QG-04),生命周期 = 页面本身,无解绑语义' },
  // STACK_V1 ST-01/PS-03 注销:`stores/public-config.ts` 曾自挂一枚 `visibilitychange`
  // 监听(永不解绑)。该腿现由 vue-query 的 focusManager 承担(库内挂、随实例生命周期),
  // 站点因此移出本仓扫描面 —— 少一处也红,这条不是删判据而是载体搬家。
  // TENNESSINE D1:自动监听轮询腿随 OAuth 流块整体迁入共享面板(载体搬家,非删判据)。
  { file: 'components/app/UpstreamOAuthFlowPanel.vue', kind: 'timeout', count: 1, why: 'SEABORGIUM_V1 D6(令⑥):多类型凭证自动监听 —— 按 envelope.interval 长轮询 oauthComplete(监听中/成功/过期三态),单枚 pollTimer(setTimeout 自递归重排);stopListen/onBeforeUnmount/宿主 active 失活复位三处清零,零第二套轮询' },
  // WO-121：调用记录刷新交回既有vue-query引擎，旧活动域定时器/监听/收站补拉已删除。
  { file: 'lib/routePrefetch.ts', kind: 'timeout', count: 1, why: 'MOSCOVIUM_V1 D10(令⑤):idle 预取回退档(仅无 requestIdleCallback 环境走 setTimeout;主档 = idle 回调,常驻零定时器)' },
  { file: 'components/app/BatchToolbar.vue', kind: 'timeout', count: 1, why: 'MOSCOVIUM_V1 D6(令⑥):批量复制 Copy⇄Check 变形复位定时器(TH-01b 单例同律;1.5s 一拍复位)' },
  {
    file: 'lib/aliyun-captcha.ts',
    kind: 'timeout',
    count: 6,
    why: 'UNQUADNILIUM 令④:官方 SDK 求解链的六枚窗(脚本加载/滑块初始化/单次验证 120s/铸造初始化/静默铸造 20s/预热 sleep)——每枚落定时 clearTimeout,代际号作废迟到回调;验证串一次性,窗口不常驻',
  },
  {
    file: 'lib/aliyun-captcha.ts',
    kind: 'listener',
    count: 2,
    why: 'UNQUADNILIUM 令④:SDK 脚本的 load/error 监听(一次性;cleanup 双解,脚本标签复用时不重复挂)',
  },
]

function countIn(code: string, re: RegExp): number {
  return [...code.matchAll(re)].length
}

describe('副作用站点单源/在册 (HS-08)', () => {
  it('扫描面非空(glob 失配会让本令静默失效)', () => {
    expect(SOURCES.length).toBeGreaterThanOrEqual(120)
  })

  it('判据可触达:样例形态必被计数', () => {
    expect(countIn('localStorage.getItem(k)', PATTERNS.storage)).toBe(1)
    expect(countIn('t = setTimeout(() => {}, 300)', PATTERNS.timeout)).toBe(1)
    expect(countIn('const o = new MutationObserver(fn)', PATTERNS.mutationObserver)).toBe(1)
    expect(countIn("window.addEventListener('error', h)", PATTERNS.listener)).toBe(1)
  })

  it('现存站点与注册表逐条相等(多一处红,少一处也红)', () => {
    const actual = new Map<string, number>()
    for (const [file, code] of SOURCES) {
      const tail = tailOf(file)
      for (const kind of Object.keys(PATTERNS) as PatternKey[]) {
        const n = countIn(code, PATTERNS[kind])
        if (n) actual.set(`${tail}#${kind}`, n)
      }
    }
    const expected = new Map(REGISTERED.map(r => [`${r.file}#${r.kind}`, r.count]))
    const extra = [...actual.entries()].filter(([k, n]) => expected.get(k) !== n)
      .map(([k, n]) => `${k} 实得 ${n}(在册 ${expected.get(k) ?? 0} 条)`)
    const stale = [...expected.entries()].filter(([k]) => !actual.has(k)).map(([k]) => `${k} 已在册却不再存在`)
    expect([...extra, ...stale], `副作用注册表失配:\n${[...extra, ...stale].join('\n')}`).toHaveLength(0)
  })

  it('Web Storage 直用只准住在 lib/storage.ts', () => {
    const offenders = SOURCES
      .filter(([, code]) => countIn(code, PATTERNS.storage) > 0)
      .map(([file]) => tailOf(file))
      .filter(f => f !== 'lib/storage.ts')
    expect(offenders, `绕过守卫层的存储直用: ${offenders.join(', ')}`).toHaveLength(0)
  })
})
