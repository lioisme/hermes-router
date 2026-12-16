import type { QueryKey } from '@tanstack/vue-query'
import { useQuery } from '@tanstack/vue-query'
import { computed, watch, type ComputedRef, type Ref } from 'vue'
import { queryClient } from '@/lib/query'
import { normalizeError, type ApiError } from '@/api'
import { notifyFromApiError, notifyWarn } from '@/lib/notify'

/**
 * 数据获取门面 —— **引擎 = `@tanstack/vue-query`**(STACK_V1 ST-01 / DEP-03)。
 *
 * 本文件只剩两件事,都是本站自己的契约,库里没有等价物:
 *  ① **ATLAS_V1 D3 行级快照契约**:写响应 = 单实体快照 `{<entity>…}`,UI 原位替换
 *    (`patchItem` / `removeItem` + APEX_V1 D11 浅合并 + CREST D5 的显式 `arrayKey`);
 *  ② **呈现策略**:读失败吐司(HORIZON D7,禁静默)、快照回写未命中告警、首载/刷新分相。
 *
 * 已经交还给库的(以前是本文件自持,共约 70 行):**竞态守卫**(`seq`)、**AbortController
 * 生命周期**、**在途去重**、**取消与垃圾回收**、失败重试策略、跨组件共享缓存。
 * 那五项正是 R-3 自己写的退役触发条件(跨页共享 / 去重 / 后台重取)—— 现在由官方实现。
 *
 * 语义对齐(逐条按旧实现核过,不是"差不多"):
 *  · 缺省 `queryKey` = 每枚句柄私有键 ⇒ 与改造前一样**永不跨组件共享**,不会突然吃到缓存;
 *  · `staleTime/gcTime = 0` ⇒ 挂载即取、卸载即弃(旧世界没有缓存层,新增隐式缓存就是行为变更);
 *  · `retry: false` ⇒ 旧实现零重试;
 *  · `run()` = `refetch()`,vue-router 侧不感知;vue-query 缺省 `cancelRefetch: true`
 *    ⇒ 与旧实现「先 abort 在途再重发」逐字同形(筛选变更后立即 run() 不会拿到旧筛选的结果);
 *  · `errorToast` 旧行为是「本次 run 失败 ⇒ 吐司」⇒ 用 `watch(error)` 复现;
 *  · `error` 在重取期间为 null(旧实现 run() 开头就清),避免「刷新中 yet 显示旧错误」。
 */

/** VANADIUM_V1 D3(V113):四值互斥的呈现相位 —— 页面只准 switch,不准自拼长度判定 */
export type ListPhase = 'loading' | 'error' | 'empty' | 'ready'

/** T 的「值为数组」的**字面量键名**联合(载荷无数组 = never) */
type ListKeys<T> = Extract<
  { [K in keyof T]-?: T[K] extends readonly unknown[] ? K : never }[keyof T],
  string
>

export type AsyncDataOptions<T> = {
  /** 挂载即取(缺省 true;`false` = 等调用方 `run()`,如弹层内按需加载) */
  immediate?: boolean
  /**
   * STACK_V1 ST-01:给了 `queryKey` 才**跨组件共享**(vue-query 的 in-flight 去重与失效面)。
   * 键必须是该次读的**全部**判别输入(页码/筛选/路径参数),漏一项 = 读到别处的数据。
   */
  queryKey?: QueryKey
  /**
   * 快照回写未命中告警(HORIZON_V1 D7/TST-03,生产可见)。
   * 缺省开;确有「未命中属正常流程」的句柄传 `false` 并附 `// HORIZON exempt:` 锚点理由。
   */
  missNotify?: false
  /**
   * STACK_V1 ST-02 终态:编译期常量目录(如 `GET /admin/vendors`)给 `Infinity` ⇒ 整场会话一次取。
   * 与 `queryKey` 是一对:无共享键则缓存活不过本句柄,给了键却不给时长 = 每次挂载仍重发。
   */
  staleTime?: number
  /** 运行态快照沿查询引擎定时重取；缺省关闭，后台页与卸载由引擎停止。 */
  refetchInterval?: number
  /** 末位观察者卸载后保留缓存的时长(ST-02 终态与 `staleTime` 同给 Infinity) */
  gcTime?: number
} & (T extends readonly unknown[]
  ? { arrayKey?: never }
  : [ListKeys<T>] extends [never]
    ? { arrayKey?: never }
    : { arrayKey: ListKeys<T> })

export interface AsyncDataHandle<T> {
  /** 可直接赋值(赋值 = `setQueryData`,与 patchItem 同一条写路径,零重取) */
  data: Ref<T | null>
  loading: Ref<boolean>
  error: Ref<ApiError | null>
  /** CRAFT_V1 D10:首次取数已 settle ⇒ 骨架(首载)与 overlay(刷新)的分相依据 */
  loadedOnce: Ref<boolean>
  /**
   * VANADIUM_V1 D3(V113):四值互斥的呈现相位 —— 骨架 / 错误 / 空 / 就绪。
   * 页面渲染分支只准吃它,禁再自行拼 `!loadedOnce && loading` 或 `list.length === 0`。
   */
  phase: ComputedRef<ListPhase>
  /** 声明数组的长度(无数组载荷 = 0);仅 `phase === 'empty'` 时才有「确为零条」含义 */
  listLength: ComputedRef<number>
  run: () => Promise<void>
  /**
   * ATLAS_V1 D3 行级就地更新:命中即原位浅替换(服务端快照为准,禁乐观更新);
   * NEXUS_V1 D1 返回是否命中,未命中响亮告警。APEX_V1 D11:浅合并保留写响应不含的列表增量列。
   */
  patchItem: <I>(match: (item: I) => boolean, apply: (item: I) => I) => boolean
  /** patch 未命中 ⇒ 兜底 run() 一次(「已保存但界面没变」不可达) */
  applySnapshot: <I>(match: (item: I) => boolean, apply: (item: I) => I) => Promise<void>
  /** 行级删除:原位移除命中元素(删除保持列表序,零整表重取) */
  removeItem: <I>(match: (item: I) => boolean) => boolean
}

/** 每枚句柄的缺省私有键序号(不共享 = 与 ST-01 之前逐字同行为) */
let privateSeq = 0

const LIST_ROOT = Symbol('list-root')

/**
 * 中止判定(POLONIUM_V1 D2 / 审计 NE-10):旧实现只认 `DOMException/AbortError`,
 * 而 HTTP 客户端侧的「主动取消」抛的是 `CanceledError`(无 response、`code='ERR_CANCELED'`)
 * ⇒ 用户切路由/换筛选触发的正常中止会被当成失败,吐司蹦出「网络异常」。
 * 三条判据:DOMException / 取消形态(name 或 code)/ 归一后的 `aborted` 档。
 * (注:本文件在 `api/` 之外 ⇒ 禁出现网络库名字面量,故以「HTTP 客户端」指代。)
 */
function isAbort(e: unknown): boolean {
  if (e instanceof DOMException && e.name === 'AbortError') return true
  const name = (e as { name?: unknown } | null)?.name
  if (name === 'AbortError' || name === 'CanceledError') return true
  if ((e as { code?: unknown } | null)?.code === 'ERR_CANCELED') return true
  return (e as { kind?: unknown } | null)?.kind === 'aborted'
}

/** 双方均为普通对象 ⇒ `{...旧, ...新}`;任一侧非对象则新值原样胜出 */
function mergeSnapshot(old: unknown, next: unknown): unknown {
  if (
    old !== null && next !== null
    && typeof old === 'object' && typeof next === 'object'
    && !Array.isArray(old) && !Array.isArray(next)
  )
    return { ...(old as object), ...(next as object) }
  return next
}

/** 取载荷里的目标数组(数组根 / 对象根的声明键);取不到 = null */
function listIn(payload: unknown, key: PropertyKey): unknown[] | null {
  if (Array.isArray(payload)) return payload
  if (payload !== null && typeof payload === 'object') {
    const v = (payload as Record<PropertyKey, unknown>)[key]
    if (Array.isArray(v)) return v
  }
  return null
}

/** 写回数组并保持根的形态 */
function withList(payload: unknown, key: PropertyKey, next: unknown[]): unknown {
  if (Array.isArray(payload)) return next
  if (payload !== null && typeof payload === 'object')
    return { ...(payload as Record<PropertyKey, unknown>), [key]: next }
  return payload
}

export function useAsyncData<T>(
  fn: (signal: AbortSignal) => Promise<T>,
  opts: AsyncDataOptions<T> = {} as AsyncDataOptions<T>,
): AsyncDataHandle<T> {
  const queryKey: QueryKey = opts.queryKey ?? ['__async-data', ++privateSeq]

  const q = useQuery({
    queryKey,
    queryFn: ({ signal }) => fn(signal),
    enabled: opts.immediate !== false,
    // 旧门面零重试零缓存 ⇒ 这两项必须钉死,否则「挂载即取」变成「按需复用」。
    // 要缓存的读点(共享 queryKey + 常量载荷)显式覆写 ⇒ 行为变更永远是调用方点名要的。
    retry: false,
    staleTime: opts.staleTime ?? 0,
    gcTime: opts.gcTime ?? 0,
    refetchInterval: opts.refetchInterval ?? false,
    refetchIntervalInBackground: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  }, queryClient)

  /**
   * 行级写走的**唯一**通道:改 cache ⇒ 所有观察者(含本句柄的 computed)一起随动。
   * 直写 `data.value` 也经此(24 处调用点因此零改)。
   */
  function write(next: unknown): void {
    queryClient.setQueryData(queryKey, next)
  }

  const data = computed<T | null>({
    get: () => (q.data.value ?? null) as T | null,
    set: next => write(next),
  }) as Ref<T | null>

  const loading = computed(() => q.isFetching.value) as Ref<boolean>
  /** 重取期间不清错误 = 旧实现没有的形态(run() 开头就清)⇒ 这里跟着 isFetching 遮掉 */
  const error = computed<ApiError | null>(() => (
    q.isFetching.value || !q.error.value ? null : normalizeError(q.error.value)
  )) as Ref<ApiError | null>
  const loadedOnce = computed(() => q.isFetched.value) as Ref<boolean>

  /**
   * VANADIUM_V1 D3(第二十一次后令②,V113):空态是**终态谓词**,不是瞬态外观。
   * 页面各自拼 `list.length === 0` 时,首帧 `data` 仍为 null ⇒ 骨架与「还没有…」同屏
   * (业主所报症状;`ProvidersPage/UpstreamModelsPage/PlatformModelsPage` 三处硬违规)。
   * 本相位把四态收成互斥的单值:页面只准 `switch`,不准再自己判长度。
   */
  function currentList(): unknown[] | null {
    const payload = data.value
    if (Array.isArray(payload)) return payload
    const key = opts.arrayKey
    if (key !== undefined && payload !== null && typeof payload === 'object') {
      const v = (payload as Record<string, unknown>)[key as string]
      if (Array.isArray(v)) return v
    }
    return null
  }
  const listLength = computed(() => currentList()?.length ?? 0)
  const phase = computed<ListPhase>(() => {
    // 已就位 = 查询 settle ∨ 载荷已有值(ATLAS D3 快照直写的句柄也算已就位)。
    // `!isFetched` 一支覆盖「排队未开跑」—— 旧形态「!loadedOnce && loading」漏掉的那一窗。
    const settled = q.isFetched.value || data.value !== null
    if (!settled) return 'loading'
    // T5(2026-12-14 令⑤):静默刷新——已有数据时轮询失败不覆盖 ready,
    // 旧数据常驻(锦上添花不打扰);无数据时才进 error 相。
    if (q.error.value && data.value === null) return 'error'
    if (currentList()?.length === 0) return 'empty'
    return 'ready'
  })

  // 读失败吐司(HORIZON D7:禁静默;豁免走 missNotify 同款锚点口径的调用方自理)
  // T5 静默刷新:曾成功取数(已有缓存)后的后台重取失败不重复吐司——
  // 下一轮轮询成功无声恢复;首载失败(无缓存)照常响亮提示。
  watch(q.error, (err) => {
    if (!err || isAbort(err)) return
    if (data.value !== null) return
    notifyFromApiError(normalizeError(err))
  })

  /**
   * CREST_V1 D5 + ST-06:只认声明的 `arrayKey`;数组根恒可用。
   * 定位不到 ⇒ 返回 LIST_ROOT 让 `listIn` 落空,走未命中告警(响亮失败,不静默空转)。
   */
  function listKey(op: string): PropertyKey {
    const payload = data.value
    if (Array.isArray(payload)) return LIST_ROOT
    if (payload !== null && typeof payload === 'object') {
      if (opts.arrayKey === undefined) {
        if (import.meta.env?.DEV)
          console.warn(`[useAsyncData] ${op}: object-root without arrayKey — 行级写无法定位`)
      }
      else if (Array.isArray((payload as Record<string, unknown>)[opts.arrayKey]))
        return opts.arrayKey
      else if (import.meta.env?.DEV)
        console.warn(`[useAsyncData] ${op}: arrayKey "${String(opts.arrayKey)}" missing on object-root`)
    }
    return LIST_ROOT
  }

  function missWarn(op: string): void {
    if (import.meta.env?.DEV)
      console.warn(`[useAsyncData] ${op} miss — row not in current data`)
    if (opts.missNotify !== false) notifyWarn('common.snapshotMiss')
  }

  function patchItem<I>(match: (item: I) => boolean, apply: (item: I) => I): boolean {
    const key = listKey('patchItem')
    const payload = data.value
    const list = listIn(payload, key)
    if (!list) {
      missWarn('patchItem')
      return false
    }
    const idx = list.findIndex(item => match(item as I))
    if (idx === -1) {
      missWarn('patchItem')
      return false
    }
    const next = list.slice()
    next[idx] = mergeSnapshot(next[idx], apply(next[idx] as I)) as I
    write(withList(payload, key, next))
    return true
  }

  async function applySnapshot<I>(match: (item: I) => boolean, apply: (item: I) => I): Promise<void> {
    if (!patchItem(match, apply)) await run()
  }

  function removeItem<I>(match: (item: I) => boolean): boolean {
    const key = listKey('removeItem')
    const payload = data.value
    const list = listIn(payload, key)
    if (!list || !list.some(item => match(item as I))) {
      missWarn('removeItem')
      return false
    }
    write(withList(payload, key, list.filter(item => !match(item as I))))
    return true
  }

  async function run(): Promise<void> {
    await q.refetch()
  }

  return {
    data, loading, error, loadedOnce, phase, listLength,
    run, patchItem, applySnapshot, removeItem,
  }
}
