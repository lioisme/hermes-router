import type { ClassValue } from "clsx"
import { clsx } from "clsx"
import { twMerge } from "tailwind-merge"

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

/**
 * STRATUM_V1 D1(业主要求①「关闭对话框后界面自己纵向滑动」)—— 模态件关闭时把焦点
 * 还给打开前元素,但**不滚页**。
 *
 * 根因(e2e `f01` 实测定位,`reka-ui@2.10.4` 与 2.10.5 同形):Dialog 关闭路径上有
 * **两条**归还腿,而 reka 自己的 `FocusScope.utils.focus()` 与 AlertDialog 的取消腿
 * 都带 `preventScroll: true` —— 唯独 `Dialog/DialogContentModal.vue` 用的是裸
 * `.focus()`:
 *   ① `onCloseAutoFocus` 事件腿(`if (!event.defaultPrevented)` 公开逃生口);
 *   ② `watch(() => props.present)` 翻转腿 ⇒ 直接 `triggerElement.focus()`,
 *      **不给任何事件口**(①拦截成功后 ② 依旧把整页滚到触发元素)。
 * 故本件两处都治:①靠 `preventDefault()`;②靠给「归还目标元素」装一层
 * `focus()` 实例覆写,强制 `preventScroll`(不改库、不持 fork、不自写滚动锁)。
 * 焦点归还本身保留 ⇒ a11y 不降级。
 */
const SCROLL_FREE_FOCUS = Symbol.for('hermes-router:scroll-free-focus')

/** 让该元素后续所有 `focus()` 调用都带 `preventScroll`(幂等;仅作用本元素实例)。 */
function neverScrollOnFocus(el: HTMLElement): void {
  if ((el as unknown as Record<symbol, boolean>)[SCROLL_FREE_FOCUS]) return
  const native = HTMLElement.prototype.focus
  Object.defineProperty(el, 'focus', {
    configurable: true,
    value: (options?: FocusOptions) => native.call(el, { ...options, preventScroll: true }),
  })
  ;(el as unknown as Record<symbol, boolean>)[SCROLL_FREE_FOCUS] = true
}

export function useNoScrollFocusRestore(): {
  onOpenAutoFocus: () => void
  onCloseAutoFocus: (event: Event) => void
} {
  let opener: HTMLElement | null = null
  return {
    onOpenAutoFocus() {
      // 事件派发期焦点仍在打开前元素上(reka 之后才把焦点移入内容)
      opener = document.activeElement instanceof HTMLElement ? document.activeElement : null
      // 腿②无事件可拦 ⇒ 先把归还目标改成「聚焦不滚动」
      if (opener) neverScrollOnFocus(opener)
    },
    onCloseAutoFocus(event: Event) {
      event.preventDefault()
      opener?.focus({ preventScroll: true })
    },
  }
}
