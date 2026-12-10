import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { recentFailures } from '@/lib/diagnostics'
import { STORAGE_KEYS } from '@/lib/storage'

/**
 * NIOBIUM_V1 D3/V120 · 偏好写入被拒必须留痕(第二十二次后令③「侧栏折叠状态刷新就丢」)。
 *
 * 链是先证通、再证可查:jsdom 里 `open` 腿的写与复原都是好的(所以「没持久化」这个
 * 按原话的定性被否证),而业主的报错仍然真实 —— 剩下唯一能解释「刷新回到完全折叠」的
 * 代码侧形态就是**写不进去**。本站缺省档恰好等于该症状 ⇒ 隐私模式 / 配额耗尽时
 * 「写失败」与「从没设过」在界面上同形,运维侧原本一条证据都拿不到。
 *
 * 判据钉在两处偏好写点(侧栏/页宽/角色快照 = `hermes-router:ui`;语种 = `hermes-router:lang`),
 * 钉的是**留痕 + 不抛**两半:HS-08 的静默策略不能因为加了留痕而变成把异常冒到点击处理器
 * (那正是当年「管理员改一次主题就能把设置页点不动」的事故形态)。
 *
 * 未覆盖(如实):`theme` 位走 `useColorMode` 自己的 storage(`stores/ui.ts:67`),
 * 本站拿不到它的写返回值 ⇒ 该位失败无留痕,登记在任务书 §14-D3。
 */
/**
 * 只换 pinia,不 `resetModules()`:留痕环住在 `lib/diagnostics` 的模块态里,
 * 重置模块会让被测 store 写进**另一个**环实例,而本文件的 `recentFailures()`
 * 还握着旧实例 ⇒ 判据恒红(本批首轮即此,不是实现坏)。
 */
async function freshUi() {
  setActivePinia(createPinia())
  const { useUiStore } = await import('../ui')
  return useUiStore()
}

describe('偏好写入留痕 (NIOBIUM D3/V120)', () => {
  beforeEach(() => {
    localStorage.clear()
    vi.restoreAllMocks()
  })

  it('setItem 被拒 ⇒ 调用方照常返回,有界环里留下一条指名键位的现场', async () => {
    const boom = new Error('QuotaExceededError: policy denies access')
    const spy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw boom })
    const ui = await freshUi()
    expect(() => { ui.sidebarOpen = true }).not.toThrow()
    await nextTick()

    const found = recentFailures().find(f => f.kind === 'storage')
    expect(found, '写失败必须进 diagnostics 环').toBeDefined()
    expect(found?.code, '现场必须指名是哪一位偏好(否则分不清侧栏与页宽)')
      .toBe(`storage_write:${STORAGE_KEYS.ui}`)
    expect(found?.message, '现场要带键名 —— 异常本体在 localSet 的闸内被吞(HS-08),'+
      '留痕位能吃到的只有「哪一位写不进」这一条信息').toContain(STORAGE_KEYS.ui)
    spy.mockRestore()
  })

  it('写入成功 ⇒ 不留新痕(否则诊断环被正常操作灌满 = 假现场)', async () => {
    const before = recentFailures().filter(f => f.kind === 'storage').length
    const ui = await freshUi()
    ui.sidebarOpen = true
    await nextTick()
    // 环是模块级共享事实,前面用例已留痕 ⇒ 判据取增量而非「零条」
    expect(recentFailures().filter(f => f.kind === 'storage')).toHaveLength(before)
    expect(JSON.parse(localStorage.getItem(STORAGE_KEYS.ui) ?? '{}').sidebarOpen).toBe(true)
  })

  it('语种位同样接线(两处偏好写点共用一枚留痕位,缺一处就是「配了不生效」的同族)', async () => {
    const { setLang } = await import('@/locales')
    const spy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('QuotaExceededError')
    })
    expect(() => setLang('en')).not.toThrow()
    expect(recentFailures().some(f => f.code === `storage_write:${STORAGE_KEYS.lang}`),
      '语种写不进必须留下指名 hermes-router:lang 的现场').toBe(true)
    spy.mockRestore()
  })
})
