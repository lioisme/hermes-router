import { afterEach, describe, expect, it, vi } from 'vitest'
import { confirmState, resetConfirm, useConfirm } from '../useConfirm'

/**
 * PALLADIUM_V1 D6(业主要求⑤)· 确认框的生命周期判据。
 *
 * `confirmState` 是模块级单例(与 `lib/notify.ts` 的单发射器同构,这个形态本身是对的),
 * 错的是它跨页驻留:换页后用户会在新页面看到一个属于旧页面的**删除确认框**,
 * 而旧页面那条 `await ask(...)` 仍挂着未答应的 Promise。
 * 另一害是本令补测出来的:HARDEN T5.2 的「延迟一个宏任务再开框」竞态防护,
 * 在**没有代次判定**时会让一个已被换页作废的询问在下一帧把框打开(幽灵弹层)。
 */

function nextMacroTask(): Promise<void> {
  return new Promise(resolve => setTimeout(resolve, 1))
}

describe('useConfirm 跨页归零 (PALLADIUM D6)', () => {
  afterEach(() => {
    resetConfirm()
    vi.useRealTimers()
  })

  it('换页复位 = 按取消了结,弹层关闭且不留挂起的 Promise', async () => {
    const { ask } = useConfirm()
    const pending = ask({ title: '删除密钥？' })
    await nextMacroTask()
    expect(confirmState.open, '开框腿未生效 = 本判据空转').toBe(true)

    resetConfirm()

    expect(confirmState.open).toBe(false)
    expect(confirmState.options, '旧页面的文案不得留在单例里').toBeNull()
    expect(await pending, '离开发起页必须按取消归还').toBe(false)
  })

  it('作废后的迟到开框定时器不得再把框打开(幽灵弹层)', async () => {
    vi.useFakeTimers()
    const { ask } = useConfirm()
    const pending = ask({ title: '删除线路？' })
    // 在开框定时器真正跑到之前先换页
    resetConfirm()
    vi.runAllTimers()

    expect(confirmState.open, '已被换页作废的询问不得开框').toBe(false)
    vi.useRealTimers()
    await expect(pending).resolves.toBe(false)
  })

  it('新询问打断旧询问时,旧的那条按取消答复(既有语义不回退)', async () => {
    const { ask } = useConfirm()
    const first = ask({ title: '第一个' })
    await nextMacroTask()
    const second = ask({ title: '第二个' })
    await nextMacroTask()

    await expect(first).resolves.toBe(false)
    expect(confirmState.open).toBe(true)
    expect(confirmState.options?.title).toBe('第二个')
    resetConfirm()
    await expect(second).resolves.toBe(false)
  })
})
