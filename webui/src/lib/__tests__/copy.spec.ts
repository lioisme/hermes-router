import { afterEach, describe, expect, it, vi } from 'vitest'

/**
 * FULLVALIDATION_V1 D1(第七十三次业主令附加现象):**复制在明文 HTTP 下必须可用**。
 *
 * 事故实证(2026-10-16 NAS `hermes-router-test:2018`,明文 HTTP + 局域网 IP):
 * `navigator.clipboard` 在非安全上下文**不存在** ⇒ 旧形
 * `await navigator.clipboard.writeText(...)` 抛 TypeError ⇒ 复制恒失败,且该原生
 * 异常经错误归一化被渲染成「页面出现异常,请刷新后重试」(业主所见)。
 *
 * 本件把两条结构性判据钉死:
 *   ① 能力缺失/被拒 ⇒ 落旧路径(`execCommand('copy')`)仍能复制成功;
 *   ② 两条路径皆失败 ⇒ 只出**具体**文案(`common.copyFailed`),绝不把异常
 *      交给 `notifyError`(那会多出一行泛化的「页面出现异常」)。
 */

const notifySuccess = vi.fn()
const notifyErrorText = vi.fn()
const notifyError = vi.fn()

vi.mock('@/lib/notify', () => ({
  notifySuccess: (...a: unknown[]) => notifySuccess(...a),
  notifyErrorText: (...a: unknown[]) => notifyErrorText(...a),
  notifyError: (...a: unknown[]) => notifyError(...a),
}))
// copy.ts 只从 locales 取 `t`(键 → 文案);测试断言键本身
vi.mock('@/locales', () => ({ t: (k: string) => k }))

import { copyText } from '@/lib/copy'

const nav = navigator as unknown as { clipboard?: unknown }
const doc = document as unknown as { execCommand?: (cmd: string) => boolean }
const origClipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
const origExec = doc.execCommand

function setClipboard(value: unknown) {
  Object.defineProperty(navigator, 'clipboard', { value, configurable: true })
}
function clearClipboard() {
  delete nav.clipboard
}

afterEach(() => {
  notifySuccess.mockClear()
  notifyErrorText.mockClear()
  notifyError.mockClear()
  if (origClipboard) Object.defineProperty(navigator, 'clipboard', origClipboard)
  else clearClipboard()
  if (origExec) doc.execCommand = origExec
  else delete doc.execCommand
})

describe('copyText:明文 HTTP(非安全上下文)兜底', () => {
  it('navigator.clipboard 缺失 ⇒ 落旧路径 execCommand 且复制成功', async () => {
    clearClipboard()
    const exec = vi.fn(() => true)
    doc.execCommand = exec

    await expect(copyText('https://host/invite/abc')).resolves.toBe(true)

    expect(exec).toHaveBeenCalledWith('copy')
    expect(notifySuccess).toHaveBeenCalledWith('common.copied')
    expect(notifyErrorText).not.toHaveBeenCalled()
    expect(notifyError).not.toHaveBeenCalled()
  })

  it('异步剪贴板抛错(权限被拒/失焦)⇒ 落旧路径再试,不把异常交给调用方', async () => {
    setClipboard({ writeText: vi.fn().mockRejectedValue(new TypeError('denied')) })
    doc.execCommand = vi.fn(() => true)

    await expect(copyText('x')).resolves.toBe(true)
    expect(notifySuccess).toHaveBeenCalledWith('common.copied')
    expect(notifyError).not.toHaveBeenCalled()
  })

  it('两条路径皆失败 ⇒ 只出具体文案(不出「页面异常」)', async () => {
    clearClipboard()
    doc.execCommand = vi.fn(() => false)

    await expect(copyText('x')).resolves.toBe(false)

    expect(notifyErrorText).toHaveBeenCalledWith('common.copyFailed')
    expect(notifyError).not.toHaveBeenCalled()
    expect(notifySuccess).not.toHaveBeenCalled()
  })

  it('自定义失败键透传', async () => {
    clearClipboard()
    doc.execCommand = vi.fn(() => false)

    await expect(copyText('x', { failKey: 'redeemCodes.copyFailed' })).resolves.toBe(false)
    expect(notifyErrorText).toHaveBeenCalledWith('redeemCodes.copyFailed')
  })

  // WO-111 G12(令⑳)断链用例:旧实现缺 focus() 且 textarea 恒挂 body —— 对话框
  // 内(焦点陷阱射程)Firefox/WebKit 复制空/false = 业主所见「复制按钮无效」。
  // 两例钉死修复形态:execCommand 执行瞬间 activeElement 必须是已聚焦的临时
  // textarea 且宿主随焦点所在容器分派;复制后焦点原位还原。
  it('焦点在对话框内 ⇒ textarea 挂进对话框容器并聚焦,复制后焦点还原', async () => {
    clearClipboard()
    const dialog = document.createElement('div')
    dialog.setAttribute('role', 'dialog')
    document.body.appendChild(dialog)
    const trigger = document.createElement('button')
    dialog.appendChild(trigger)
    trigger.focus()
    expect(document.activeElement).toBe(trigger)

    let mountHost: Element | null = null
    doc.execCommand = vi.fn(() => {
      const ta = document.activeElement as HTMLTextAreaElement | null
      expect(ta?.tagName).toBe('TEXTAREA')
      mountHost = ta?.parentElement ?? null
      return true
    })

    await expect(copyText('secret')).resolves.toBe(true)

    expect(mountHost).toBe(dialog)
    expect(document.activeElement).toBe(trigger)
    dialog.remove()
  })

  it('焦点在 body ⇒ textarea 挂 body,复制后焦点还原', async () => {
    clearClipboard()
    const trigger = document.createElement('button')
    document.body.appendChild(trigger)
    trigger.focus()

    let mountHost: Element | null = null
    doc.execCommand = vi.fn(() => {
      const ta = document.activeElement as HTMLTextAreaElement | null
      expect(ta?.tagName).toBe('TEXTAREA')
      mountHost = ta?.parentElement ?? null
      return true
    })

    await expect(copyText('x')).resolves.toBe(true)

    expect(mountHost).toBe(document.body)
    expect(document.activeElement).toBe(trigger)
    trigger.remove()
  })
})

describe('copyText:安全上下文(异步剪贴板在役)', () => {
  it('writeText 成功 ⇒ 直接返回 true,不落旧路径', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    setClipboard({ writeText })
    const exec = vi.fn(() => true)
    doc.execCommand = exec

    await expect(copyText('secret')).resolves.toBe(true)

    expect(writeText).toHaveBeenCalledWith('secret')
    expect(exec).not.toHaveBeenCalled()
  })
})
