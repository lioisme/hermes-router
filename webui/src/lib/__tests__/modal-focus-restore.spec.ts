import { describe, expect, it, vi } from 'vitest'
import { useNoScrollFocusRestore } from '@/lib/utils'

/**
 * STRATUM_V1 D1(业主要求①「调出再关闭对话框后界面自己纵向滑动」= 不变量 V31)。
 *
 * 根因在库侧:reka `DialogContentModal` 关闭时以**裸 `focus()`** 归还焦点(无
 * `preventScroll`),触发元素在视口外 ⇒ 文档滚到该元素。修复 = 用 reka 的公开逃生口
 * (`close-auto-focus` 事件,其内臂以 `if (!event.defaultPrevented)` 让位)自行归还。
 *
 * 本件测两件事:① 该逻辑成立(preventDefault 先行 + `focus({preventScroll:true})`);
 * ② 三枚模态 wrapper 真的挂上了这一对(漏挂一枚 = 那一面继续跳,且 vue-tsc 抓不到)。
 * 像素侧真值(打开→滚动→关闭 → `scrollY` 等值)= e2e `f01-focus-restore`。
 */

/** 与 reka 同形的可阻止默认事件(其内臂只看 `defaultPrevented`) */
function closableEvent() {
  return { defaultPrevented: false, preventDefault() { this.defaultPrevented = true } }
}

describe('模态关闭焦点归还不得滚页 (STRATUM D1 / V31)', () => {
  it('close 臂必须 preventDefault 并以 preventScroll 归还', () => {
    const opener = document.createElement('button')
    const inDialog = document.createElement('button')
    document.body.append(opener, inDialog)

    opener.focus()
    expect(document.activeElement).toBe(opener)
    const restore = useNoScrollFocusRestore()
    restore.onOpenAutoFocus() // 真实时序:此臂先于 reka 移焦 ⇒ 记到的就是 opener

    inDialog.focus() // reka 把焦点移入内容
    const focusWith = vi.spyOn(opener, 'focus')
    const event = closableEvent()
    restore.onCloseAutoFocus(event as unknown as Event)

    expect(event.defaultPrevented).toBe(true)
    expect(focusWith).toHaveBeenCalledWith({ preventScroll: true })
    focusWith.mockRestore()
  })

  it('归还目标上的**裸** focus() 也必须不滚(reka present 翻转腿无事件口)', () => {
    // 根因腿②:`DialogContentModal` 的 `watch(present)` 直接 `triggerElement.focus()`,
    // 不给 `close-auto-focus` 拦截机会 ⇒ 只能让该元素的 focus 天生带 preventScroll。
    document.body.innerHTML = ''
    const opener = document.createElement('button')
    document.body.append(opener)
    opener.focus()

    const native = vi.spyOn(HTMLElement.prototype, 'focus')
    const restore = useNoScrollFocusRestore()
    restore.onOpenAutoFocus()

    opener.focus() // 库的裸调用(零参数)
    // 原型 spy 只记参数(`this` 不入 args);覆写层必须以 native.call(el, {preventScroll}) 转发
    expect(native).toHaveBeenLastCalledWith({ preventScroll: true })
    expect(native.mock.lastCall?.[0]).toHaveProperty('preventScroll', true)

    // 幂等:再次开框不得二次包裹(包裹链累积 = 每次 focus 多跑一层)
    const callsBefore = native.mock.calls.length
    restore.onOpenAutoFocus()
    opener.focus()
    expect(native.mock.calls.length - callsBefore).toBe(1)
    native.mockRestore()
  })

  it('无打开前聚焦元素(body)时不抛错、不冒充归还', () => {
    document.body.innerHTML = ''
    const restore = useNoScrollFocusRestore()
    restore.onOpenAutoFocus()
    expect(() => restore.onCloseAutoFocus(closableEvent() as unknown as Event)).not.toThrow()
  })

  it('全部模态 wrapper 接线(漏一枚 = 那一面继续跳)', () => {
    const sources = Object.entries(
      import.meta.glob<string>('../../components/ui/**/*Content.vue', {
        eager: true,
        query: '?raw',
        import: 'default',
      }),
    )
    const modal = sources.filter(([file, src]) =>
      /\/(dialog|alert-dialog|sheet)\/[A-Za-z]*Content\.vue$/.test(file) && /DialogPortal/.test(src))
    // 下限自证:glob 空命中会让「零违规」变假绿(本仓在册教训)
    expect(modal.length).toBeGreaterThanOrEqual(3)
    for (const [file, src] of modal) {
      expect(src, file).toContain('@close-auto-focus="onCloseAutoFocus"')
      expect(src, file).toContain('@open-auto-focus="onOpenAutoFocus"')
    }
  })
})
