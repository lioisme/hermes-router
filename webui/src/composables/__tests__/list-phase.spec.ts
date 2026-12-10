import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { nextTick, ref } from 'vue'

/** vue-query 的 settle 经多层微任务 ⇒ 轮询等待,不在用例里手搓 flush 次数 */
const until = async (fn: () => void) => vi.waitFor(fn, { timeout: 1500 })
import { useAsyncData } from '@/composables/useAsyncData'

/**
 * VANADIUM_V1 D3(第二十一次后令②,V113)契约:空态是**终态谓词**,不是瞬态外观。
 *
 * 业主所报症状 = 刷新提供商/上游模型/平台模型页时先闪「还没有…」。根因不是时序,
 * 是结构:页面各自拼 `list.length === 0`,而首帧 `data` 恒为 null ⇒ 该谓词首帧必真。
 * 本组用例钉的就是「首帧不得为 empty」+ 四相互斥。
 */

describe('useAsyncData.phase 首帧相位 (VANADIUM_V1 D3)', () => {
  it('取数未 settle ⇒ loading,绝不是 empty(业主症状的反证)', async () => {
    let release!: (v: string[]) => void
    const h = useAsyncData<string[]>(() => new Promise<string[]>(r => (release = r)))
    await until(() => expect(h.data.value).toBe(null))
    // 首帧:载荷仍为 null ⇒ 旧形态 `list.length === 0` 在此刻为真(缺陷本体)
    expect(h.data.value).toBe(null)
    expect(h.phase.value).toBe('loading')

    release([])
    await until(() => expect(h.phase.value).toBe('empty'))
  })

  it('immediate:false 未 run ⇒ loading(按需加载面也不得闪空态)', () => {
    const h = useAsyncData<string[]>(async () => [], { immediate: false })
    expect(h.phase.value).toBe('loading')
  })

  it('失败 ⇒ error(错误/空双分,重试只属该相)', async () => {
    const h = useAsyncData<string[]>(() => Promise.reject(new Error('boom')))
    await until(() => expect(h.phase.value).toBe('error'))
    expect(h.phase.value).toBe('error')
    expect(h.error.value).not.toBe(null)
  })

  it('对象根 + arrayKey:长度只取声明的那枚数组', async () => {
    const rows = ref<Array<{ id: number }>>([])
    const h = useAsyncData<{ channels: Array<{ id: number }>, total: number }>(
      async () => ({ channels: rows.value, total: 9 }),
      { arrayKey: 'channels' },
    )
    await until(() => expect(h.phase.value).toBe('empty'))
    rows.value = [{ id: 1 }, { id: 2 }]
    await h.run()
    await until(() => expect(h.listLength.value).toBe(2))
    expect(h.phase.value).toBe('ready')
  })

  it('四相互斥:任一时刻恰一相成立(单表达式的构造保证)', async () => {
    const h = useAsyncData<string[]>(async () => ['x'])
    for (const _ of Array.from({ length: 3 })) {
      await nextTick()
      const matched = ['loading', 'error', 'empty', 'ready'].filter(k => h.phase.value === k)
      expect(matched).toHaveLength(1)
    }
    expect(h.phase.value).toBe('ready')
  })
})

/**
 * V113 的结构面判据(取代 shell 臂):服务端列表的呈现分支必须**只**由 `phase` 决定。
 * 规则可机检且跨行 ⇒ 落 vitest 而非二值 shell 臂(本仓纪律:计数/唯一声明位判据归 vitest)。
 */
describe('业务面空态必须吃 phase (VANADIUM_V1 D3)', () => {
  const SRC = join(process.cwd(), 'src')
  const walk = (dir: string): string[] => readdirSync(dir).flatMap((name) => {
    const full = join(dir, name)
    if (statSync(full).isDirectory()) return walk(full)
    return full.endsWith('.vue') ? [full] : []
  })
  const offenders: string[] = []
  let observed = 0
  for (const file of walk(SRC)) {
    const text = readFileSync(file, 'utf8')
    if (!text.includes('<Empty') || file.includes('/components/ui/')) continue
    // 显式豁免(本仓在册形态):落点带 `// VANADIUM exempt:` 锚点 + 理由 ⇒ 不受相位约束
    if (/VANADIUM exempt:/.test(text)) continue
    // 只对「吃服务端列表」的落点要求相位(本地态如调试台会话条目不受约束)
    if (!/useAsyncData|Handle\./.test(text)) continue
    observed += 1
    // 链根必须已迁到 phase;裸 `!x.loadedOnce && x.loading` 或长度直判 = 违规形态
    if (!/phase(\.value)? === 'loading'/.test(text) && !/phase(\.value)? === 'empty'/.test(text))
        offenders.push(relative(SRC, file))
  }
  it('扫描器自证:命中面足够大(空扫 = 假绿)', () => {
    expect(observed, '含 <Empty> 的服务端列表文件数').toBeGreaterThanOrEqual(20)
  })
  it('空态落点的加载相位只出自单源', () => {
    expect(offenders, `这些文件仍在自拼加载/空态谓词: ${offenders.join(', ')}`).toEqual([])
  })
})
