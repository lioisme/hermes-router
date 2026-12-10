/**
 * STACK_V1 QG-04:「错误可归因」的单源面(不变量 V12 的排查腿)。
 *
 * 原判 = 错误只出吐司:无上报、无 `requestId` 关联、生产无 source map。三腿里**只有上报**
 * 被拍板不做:本站是**自部署**网关,
 * 任何匿名 `POST /client-errors` 都是给运维方新增滥用面,且把用户机上的堆栈汇聚到
 * 部署者库里属数据出境决策 —— 那是产品级拍板,不是审计能自行落的东西。
 * 因此这里落**零上传**的另两腿,让运维方一问一答就能定位:
 *  ① 关联:每枚失败响应在后端都带 `x-request-id`(AGENTS 横切约定),在此处与路由、
 *    稳定码、时刻一起入有界环 ⇒ 一条可复制的 JSON 就是完整现场;
 *  ② source map:CI 以 `HERMES_ROUTER_SOURCEMAP=hidden` 单独产出并上传为构建工件,
 *    **不随 dist 下发**(rust-embed 会把 dist 全量公开,`.map` 在里面 = 源码公开)。
 *
 * 环上界是刻意的:长驻标签页里逐条累积失败 = 无界内存,与本仓 V60「观察器与计时器
 * 单例 + 有界」同一口径;超出即丢最旧一条(排查要的是**最近**现场)。
 */

/** 一条失败现场。字段全是**内部排查**用语,永不进用户可见文案(机制旁白禁令)。 */
export interface FailureRecord {
  at: number
  /** api = 已归一的接口失败;vue = 组件未捕获异常;rejection = 未处理的 promise;
   *  window = 脚本级错误;storage = Web Storage 写入被拒(隐私模式 / 配额,NIOBIUM V120) */
  kind: 'api' | 'vue' | 'rejection' | 'window' | 'storage'
  message: string
  code: string | null
  requestId: string | null
  route: string
  stack: string | null
}

const RING_MAX = 20
const ring: FailureRecord[] = []

/**
 * OSMIUM_V1 D1(业主要求①「卡顿甚至闪退」·不变量 V64):**错误风暴不得自我放大**。
 *
 * 同签名(`kind` + `code` + 归一后的消息)在静默窗内只记一条,并返回 `false` 让装配根
 * **不**再弹第二枚吐司。触发点是真实存在的:`ResizeObserver loop completed with
 * undelivered notifications` 走 `window.onerror` 腿,一次布局抖动可连发数十条 ——
 * 旧形态每条都做「整环 `JSON.stringify` + 建吐司」,即 O(环) 序列化和 O(n) DOM 插入,
 * 于是「卡」被放大成「无响应、标签页被杀」。
 */
const DEDUPE_WINDOW_MS = 2000
let lastSig = ''
let lastAt = 0

/** 路由读取器由装配根(`main.ts`)注入 —— 本模块反向 import router 会成环
 *  (router → guards → stores → api → 本模块)。 */
let routeOf: () => string = () => 'unknown'

export function setDiagnosticsRouteReader(read: () => string): void {
  routeOf = read
}

/**
 * NIOBIUM_V1 D3/V120 · 偏好写入被拒的唯一留痕位(第二十二次后令③)。
 *
 * 不抛、不发吐司、不改变「回落缺省」这一用户可见行为(HS-08 的策略原样维持:
 * 隐私模式 / 配额耗尽时把异常冒到点击处理器 = 管理员改一次主题就能把设置页点不动),
 * 只往有界环里放一条带键名的现场(同签名 2s 去重,不构成风暴)。理由很具体:
 * 本站侧栏缺省档 = 完全折叠 ⇒「写不进去」与「用户从没设过」在界面上**同形**,
 * 于是业主报「每次刷新就丢」时运维侧原本一条证据都拿不到。
 * `kind: 'storage'` + `code: storage_write:<键>` 让 `diagnosticsDump()` 直接指名
 * 是哪一位偏好、被什么异常拒了。
 */
export function notePreferenceWriteFailure(key: string): void {
  recordFailure({
    kind: 'storage',
    error: new Error(`preference write refused (private mode / quota): ${key}`),
    code: `storage_write:${key}`,
  })
}

function oneLine(value: string | undefined | null, max = 400): string {
  if (!value) return ''
  const flat = value.replace(/\s*\n\s*/g, ' ').trim()
  return flat.length > max ? `${flat.slice(0, max)}…` : flat
}

/** 记一条失败现场；返回**是否真的落了新记录**（`false` = 静默窗内的重复签名）。 */
export function recordFailure(input: {
  kind: FailureRecord['kind']
  error: unknown
  code?: string | null
  requestId?: string | null
  stack?: string | null
}): boolean {
  const { kind, error, code = null, requestId = null, stack = null } = input
  const message = error instanceof Error ? oneLine(error.message) : oneLine(String(error))
  const now = Date.now()
  const sig = `${kind}|${code ?? ''}|${message}`
  if (sig === lastSig && now - lastAt < DEDUPE_WINDOW_MS) {
    lastAt = now
    return false
  }
  lastSig = sig
  lastAt = now
  ring.push({ at: now, kind, message, code, requestId, route: routeOf(), stack: oneLine(stack, 1200) })
  if (ring.length > RING_MAX) ring.splice(0, ring.length - RING_MAX)
  return true
}

/** 最近的失败现场(只读副本;新→旧)。 */
export function recentFailures(): FailureRecord[] {
  return [...ring].reverse()
}

/**
 * 一条可复制的完整现场:运维方要「刚才那个报错」时,用户/前端只需贴这一行。
 * 走 `console.error`,不经吐司 ⇒ 用户可见面零机制旁白。
 */
export function diagnosticsDump(extra: Record<string, unknown> = {}): string {
  return JSON.stringify({
    at: new Date().toISOString(),
    url: routeOf(),
    lang: document.documentElement.lang,
    theme: document.documentElement.classList.contains('dark') ? 'dark' : 'light',
    agent: navigator.userAgent,
    failures: recentFailures(),
    ...extra,
  })
}

/**
 * 三条「漏网之鱼」腿的唯一记录口(V12 的结构性收口:漏一个 catch 也必须留现场)。
 *
 * **刻意不 import `lib/notify`**:`notify → api/http → diagnostics` 已经成链,反向再指一次
 * 就是循环导入。吐司由装配根(`main.ts`)在同一处发起 —— 记录与呈现同点、无环。
 */
export function reportUnhandled(error: unknown, source: FailureRecord['kind'], info?: string): boolean {
  const recorded = recordFailure({
    kind: source,
    error,
    stack: error instanceof Error ? error.stack ?? null : null,
  })
  // 第二参只带 error 本体:旧形态顺手展开 `diagnosticsDump()` 看似贴心,实际给
  // **每条**未捕获错误加一次 O(环) JSON 序列化 —— 风暴期这本身就是最大的成本项(V64)。
  // 完整现场仍是公开面:运维方要时由人执行 `diagnosticsDump()` 复制。
  console.error(`[hermes-router] unhandled ${source}${info ? ` (${info})` : ''}`, error)
  return recorded
}
