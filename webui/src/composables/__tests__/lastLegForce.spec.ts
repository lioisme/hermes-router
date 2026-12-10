/**
 * 历史任务书 D3 · CADMIUM R9 的前端通路 —— `withLastLegForce` 行为判据。
 *
 * 后端已经给出知情拒绝(409 `last_routable_leg`,含受影响模型清单),本件补的是
 * 「管理员读得到因由、走不通放行」缺的那一半:先尝试 → 收 409 → 确认 → 同一次
 * 调用带 `force=true` 重试。判据只认稳定码,不认文案(后端英文串禁直穿,V12/HORIZON D7)。
 */
import { describe, it, expect, vi } from 'vitest'
import { withLastLegForce } from '../lastLegForce'
import type { ConfirmOptions } from '../useConfirm'
import { ApiError } from '@/api'

const legConflict = () => new ApiError('disabling this leg leaves …', 409, { code: 'last_routable_leg' })

describe('withLastLegForce', () => {
  it('首试成功 ⇒ 不弹确认、不重试(通路透传,零行为变化)', async () => {
    const send = vi.fn(async (force: boolean) => `ok:${force}`)
    const ask = vi.fn(async () => true)
    await expect(withLastLegForce(send, ask)).resolves.toBe('ok:false')
    expect(send).toHaveBeenCalledTimes(1)
    expect(ask).not.toHaveBeenCalled()
  })

  it('非知情放行类错误 ⇒ 原样上抛,不弹确认(禁把普通失败喂进放行通路)', async () => {
    const err = new ApiError('nope', 422, { code: 'invalid_protocol' })
    const send = vi.fn(async () => { throw err })
    const ask = vi.fn(async () => true)
    await expect(withLastLegForce(send, ask)).rejects.toBe(err)
    expect(ask).not.toHaveBeenCalled()
    expect(send).toHaveBeenCalledTimes(1)
  })

  it('409 知情放行 + 用户取消 ⇒ 原错误上抛(取消是决策,不是静默吞)', async () => {
    const send = vi.fn(async () => { throw legConflict() })
    const ask = vi.fn(async () => false)
    const p = withLastLegForce(send, ask)
    await expect(p).rejects.toMatchObject({ code: 'last_routable_leg' })
    expect(send).toHaveBeenCalledTimes(1)
    expect(ask).toHaveBeenCalledTimes(1)
  })

  it('409 知情放行 + 用户确认 ⇒ 同一次调用带 force=true 重试并返回重试值', async () => {
    const send = vi.fn(async (force: boolean) => {
      if (!force) throw legConflict()
      return 'forced-ok'
    })
    const ask = vi.fn(async () => true)
    await expect(withLastLegForce(send, ask)).resolves.toBe('forced-ok')
    expect(send).toHaveBeenNthCalledWith(1, false)
    expect(send).toHaveBeenNthCalledWith(2, true)
    expect(ask).toHaveBeenCalledTimes(1)
  })

  it('裸 axios 形状的错误(资源层直抛,归一只在吐司层)同样被认出并走放行', async () => {
    // 实测根因:api 资源层 `http.put` 抛出的是 **AxiosError**(code=ERR_BAD_REQUEST),
    // ApiError 只在 notifyError/apiErrorMessage 链里产生 ⇒ 护栏必须自己先归一,
    // 否则 instanceof 恒 false(第一版就是这样:确认框永远不出现)。
    const axiosish = Object.assign(new Error('Request failed with status code 409'), {
      name: 'AxiosError',
      isAxiosError: true,
      code: 'ERR_BAD_REQUEST',
      response: { status: 409, data: { error: { message: '…', code: 'last_routable_leg' } }, headers: {} },
    })
    const send = vi.fn(async (force: boolean) => { if (!force) throw axiosish; return 'forced' })
    const ask = vi.fn(async () => true)
    await expect(withLastLegForce(send, ask)).resolves.toBe('forced')
    expect(send).toHaveBeenNthCalledWith(2, true)
  })

  it('确认文案 = 纯后果说明(五语新键 common.lastLegConfirm),不含机制旁白/后端英文串', async () => {
    const send = vi.fn(async (force: boolean) => { if (!force) throw legConflict(); return 'x' })
    const ask = vi.fn(async (_o: ConfirmOptions) => true)
    await withLastLegForce(send, ask)
    const opts = ask.mock.calls[0]?.[0]
    expect(opts).toBeDefined()
    const title = opts!.title
    expect(title).not.toContain('force=true') // 机制旁白禁令:不把 API 参数喷给用户
    expect(title.length).toBeGreaterThan(10)
    expect(title).not.toContain('disabling this leg leaves') // 后端英文串
  })
})

describe('真 ask 链路(不注入替身,量 open 状态机)', () => {
  it('409 → 真 ask → confirmState.open 翻真;settle(true) → force 重试', async () => {
    vi.useFakeTimers()
    const { useConfirm, confirmState, settle } = await import('../useConfirm')
    const send = vi.fn(async (force: boolean) => { if (!force) throw legConflict(); return 'forced-ok' })
    const p = withLastLegForce(send, useConfirm().ask)
    await Promise.resolve()
    await Promise.resolve()
    await Promise.resolve()
    const mid = { open: confirmState.open, hasOptions: confirmState.options !== null, sendCalls: send.mock.calls.length, settled: await Promise.race([p.then(() => 'done'), Promise.resolve('pending')]) }
    vi.advanceTimersByTime(1)
    expect(confirmState.open, `ask 后 open 必须为 true;mid=${JSON.stringify(mid)}`).toBe(true)
    settle(true)
    await expect(p).resolves.toBe('forced-ok')
    vi.useRealTimers()
  })
})
