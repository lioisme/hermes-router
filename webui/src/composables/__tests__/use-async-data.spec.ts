import { describe, expect, it, vi } from 'vitest'
import { nextTick, ref, toRaw } from 'vue'
import { useAsyncData } from '@/composables/useAsyncData'
import { invalidateServerState } from '@/lib/query'

/**
 * ATLAS_V1 P2 契约(§6.3):patchItem / prependItem / removeItem ——
 * 行级就地更新,数据原位替换,不触发 run()(零整表重取、零遮罩)。
 * 覆盖两种 data 形态:数组根(直连列表)与分页对象根({items,total} 等)。
 */

function defer<T>() {
  let resolve!: (v: T) => void
  const promise = new Promise<T>((r) => { resolve = r })
  return { promise, resolve }
}

describe('useAsyncData 行级就地更新 (ATLAS_V1 D3)', () => {
  it('patch-item-no-full-refetch: 数组根原位替换且不发起请求', async () => {
    const gate = defer<Array<{ id: number, name: string }>>()
    let calls = 0
    const handle = useAsyncData<Array<{ id: number, name: string }>>(async () => {
      calls++
      return gate.promise
    }, { immediate: false })
    handle.data.value = [{ id: 1, name: 'a' }, { id: 2, name: 'b' }]
    handle.patchItem<{ id: number, name: string }>(
      item => item.id === 2,
      item => ({ ...item, name: 'b2' }),
    )
    await nextTick()
    expect(calls).toBe(0) // 未发起任何请求
    expect(handle.data.value).toEqual([{ id: 1, name: 'a' }, { id: 2, name: 'b2' }])
  })

  it('分页对象根:声明 arrayKey 才定位(ST-06 删「首个数组字段」启发式)', async () => {
    const handle = useAsyncData<{ users: Array<{ id: number, active: boolean }>, total: number }>(
      async () => ({ users: [], total: 0 }), { immediate: false, arrayKey: 'users' },
    )
    handle.data.value = { users: [{ id: 7, active: true }], total: 1 }
    handle.patchItem<{ id: number, active: boolean }>(
      item => item.id === 7,
      item => ({ ...item, active: false }),
    )
    await nextTick()
    expect(handle.data.value).toEqual({ users: [{ id: 7, active: false }], total: 1 })
  })

  /**
   * ST-06 的反臂 = 本件存在的理由:旧实现会「挑第一个数组字段」并**静默**改错字段,
   * 而后端换一次响应字段序就能让非首行 patch 空转(CREST D5 的 P0 形态)。
   * 两层判据一次跑完:① 类型层 —— 含数组字段的对象根不点名 ⇒ `@ts-expect-error`
   * 必须**真的**报错(类型被削弱时该行变「unused expect-error」⇒ vue-tsc 红);
   * ② 运行时层 —— 即便绕过类型,也必须响亮失败(返回 false)而非猜一个数组。
   */
  it('对象根未点名 arrayKey ⇒ 编译期拒绝 + 运行期返回 false 零改写', async () => {
    const handle = useAsyncData<{ users: Array<{ id: number }>, meta: Array<string> }>(
      async () => ({ users: [], meta: [] }),
      // @ts-expect-error ST-06:arrayKey 对此载荷为必填
      { immediate: false, missNotify: false },
    )
    const before = { users: [{ id: 7 }], meta: ['a'] }
    handle.data.value = before
    expect(handle.patchItem<{ id: number }>(item => item.id === 7, () => ({ id: 999 }))).toBe(false)
    // 零改写的两条证据(ST-01 改引擎后同一性要经 toRaw 取:vue-query 把读出的对象包成
    // 响应式代理,`toBe(before)` 测的就不再是「有没有改写」而是「引擎用哪种代理」——
    // 深比较钉内容,toRaw 钉「缓存里还是同一枚对象 ⇒ 没被复制或替换」)
    expect(handle.data.value).toEqual(before)
    expect(toRaw(handle.data.value!) ).toBe(before)
  })

  it('crest-d5-object-root-non-first-row: 对象根多行,非首行 patch/remove 即时生效', async () => {
    // CREST_V1 D5 根因回归:旧 `match(v[0])` 首元素猜测只对第 1 行命中,
    // 第 2..N 行静默空转(「只有第一个开关能操作,其余须刷新」)。
    type Row = { id: number, active: boolean }
    const handle = useAsyncData<{ channels: Row[], total: number }>(
      async () => ({ channels: [], total: 0 }), { immediate: false, arrayKey: 'channels' },
    )
    handle.data.value = {
      channels: [{ id: 1, active: true }, { id: 2, active: true }, { id: 3, active: true }],
      total: 3,
    }
    handle.patchItem<Row>(item => item.id === 3, item => ({ ...item, active: false }))
    await nextTick()
    expect(handle.data.value!.channels[2]).toEqual({ id: 3, active: false })
    expect(handle.data.value!.channels[0]).toEqual({ id: 1, active: true })
    handle.removeItem<Row>(item => item.id === 2)
    await nextTick()
    expect(handle.data.value!.channels.map(c => c.id)).toEqual([1, 3])
  })

  it('crest-d5-array-key-precedence: 显式 arrayKey 优先于首个数组字段', async () => {
    // 对象根含多数组时,声明键定位实体数组,另一数组不误伤。
    type Row = { id: number, active: boolean }
    const handle = useAsyncData<{ meta: number[], rows: Row[] }>(
      async () => ({ meta: [], rows: [] }), { immediate: false, arrayKey: 'rows' },
    )
    handle.data.value = { meta: [9], rows: [{ id: 1, active: true }, { id: 2, active: true }] }
    handle.patchItem<Row>(item => item.id === 2, item => ({ ...item, active: false }))
    await nextTick()
    expect(handle.data.value).toEqual({ meta: [9], rows: [{ id: 1, active: true }, { id: 2, active: false }] })
  })

  it('nexus-d1-patch-miss-returns-false-and-apply-snapshot-refetches: 未命中不静默', async () => {
    let calls = 0
    const handle = useAsyncData<Array<{ id: number, active: boolean }>>(async () => {
      calls++
      return [{ id: 1, active: true }]
    }, { immediate: false })
    handle.data.value = [{ id: 1, active: true }]
    const hit = handle.patchItem<{ id: number, active: boolean }>(i => i.id === 2, i => ({ ...i, active: false }))
    expect(hit).toBe(false)
    await handle.applySnapshot<{ id: number, active: boolean }>(i => i.id === 2, i => ({ ...i, active: false }))
    expect(calls).toBe(1)
    expect(handle.data.value).toEqual([{ id: 1, active: true }])
  })

  it('nexus-d1-apply-snapshot-hits-without-refetch', async () => {
    let calls = 0
    const handle = useAsyncData<{ routes: Array<{ id: number, is_active: boolean }>, total: number }>(
      async () => {
        calls++
        return { routes: [], total: 0 }
      },
      { immediate: false, arrayKey: 'routes' },
    )
    handle.data.value = { routes: [{ id: 5, is_active: false }], total: 1 }
    await handle.applySnapshot<{ id: number, is_active: boolean }>(
      i => i.id === 5,
      () => ({ id: 5, is_active: true }),
    )
    expect(calls).toBe(0)
    expect(handle.data.value!.routes[0]).toEqual({ id: 5, is_active: true })
  })

  it('remove-item: 原位移除,保持列表序', async () => {
    const handle = useAsyncData<Array<{ id: number }>>(
      async () => [], { immediate: false },
    )
    handle.data.value = [{ id: 1 }, { id: 2 }, { id: 3 }]
    handle.removeItem<{ id: number }>(item => item.id === 2)
    await nextTick()
    expect(handle.data.value).toEqual([{ id: 1 }, { id: 3 }])
  })

  it('merge-snapshot: 写响应缺列表增量列时旧行独有键保留(APEX_V1 D11)', async () => {
    // 场景 = 路由启停:PUT 快照仅含裸形 {id,is_active},列表行形含归属增量列;
    // 旧「整行替换」语义会把 channel_slug/vendor_model_id 洗成 undefined
    // (名称列渲染 `#undefined` 的根因),新浅合并语义零丢列。
    const handle = useAsyncData<Array<Record<string, unknown>>>(
      async () => [], { immediate: false },
    )
    handle.data.value = [{ id: 9, is_active: true, channel_slug: 'acme', vendor_model_id: 'gpt-x' }]
    handle.patchItem<Record<string, unknown>>(
      item => item.id === 9,
      () => ({ id: 9, is_active: false }),
    )
    await nextTick()
    expect(handle.data.value).toEqual([
      { id: 9, is_active: false, channel_slug: 'acme', vendor_model_id: 'gpt-x' },
    ])
    // 同名键仍以服务端快照为准(合并方向不可反)
    handle.patchItem<Record<string, unknown>>(
      item => item.id === 9,
      () => ({ is_active: true, vendor_model_id: 'renamed' }),
    )
    await nextTick()
    expect(handle.data.value![0]).toMatchObject({ is_active: true, vendor_model_id: 'renamed', channel_slug: 'acme' })
  })

  it('run() 语义不变:shallowRef 整体替换 + loadedOnce 分相', async () => {
    const gate = defer<string[]>()
    const handle = useAsyncData<string[]>(() => gate.promise, { immediate: false })
    expect(handle.loadedOnce.value).toBe(false)
    const p = handle.run()
    expect(handle.loading.value).toBe(true)
    gate.resolve(['x'])
    await p
    expect(handle.loading.value).toBe(false)
    expect(handle.loadedOnce.value).toBe(true)
    expect(handle.data.value).toEqual(['x'])
    // ref 类型仅为类型面回归检查(项目内既有用法);运行面读 .value
    const _ref: RefProbe = ref(0)
    void _ref.value
  })
})

type RefProbe = ReturnType<typeof ref<number>>

/**
 * STACK_V1 ST-01 的行为判据(台账原文:「同 key 双组件挂载只发 1 次请求」)。
 *
 * 这条**旧门面结构上做不到**:它没有共享缓存,两枚句柄各发一次、各持一份数据,
 * 所以旧世界只能靠「写后手工接线」保持一致(R-3 登记的正是这套自研触发条件)。
 * 交给 vue-query 后,同键 = 同一枚在途请求 ⇒ 断言的就是引擎本尊的行为。
 */
describe('跨组件共享与失效(ST-01 判据)', () => {
  it('同 queryKey 双挂载只发一次请求,失效后两边一起重取', async () => {
    let calls = 0
    // 计数与载荷分开写:一次取数只加一次(自踩记录:曾把 calls++ 与 id:++calls 混用,一支用例发了两次增量 ⇒ 判据永远对不上)
    const loader = async () => { calls += 1; return { rows: [{ id: calls }] } }
    const key = ['users', 1] as const

    const a = useAsyncData(loader, { queryKey: key, arrayKey: 'rows' })
    const b = useAsyncData(loader, { queryKey: key, arrayKey: 'rows' })
    await vi.waitFor(() => expect(calls).toBe(1))
    await nextTick()
    expect(a.data.value).toEqual(b.data.value)

    // 失效 = 官方 invalidate:两枚观察者一起重取(旧门面需逐处手工接线)
    await invalidateServerState(key)
    await vi.waitFor(() => expect(calls).toBe(2))
    await nextTick()
    expect(a.data.value).toEqual(b.data.value)
  })

  it('缺省私有键 ⇒ 不共享(与 ST-01 之前逐字同行为)', async () => {
    let calls = 0
    const loader = async () => { calls++; return [] as number[] }
    useAsyncData(loader)
    useAsyncData(loader)
    await vi.waitFor(() => expect(calls).toBe(2))
  })
})
