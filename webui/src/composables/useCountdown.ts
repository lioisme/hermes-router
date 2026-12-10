import type { Ref } from 'vue'
import { onScopeDispose } from 'vue'

/**
 * 1Hz 倒计时(RHODIUM_V1 D16,业主要求⑯)。
 *
 * 旧形态在 `RegisterPage` / `VerifyEmailPage` 各写一份 `setInterval`,**只在归零时**
 * clear ⇒ 用户在冷却期内导航离开,就留下一个每秒写已卸载组件 ref 的活计时器。
 * 本件在 setup 期同步创建 ⇒ `onScopeDispose` 有效(Vue 仅在 setup 同步段持有实例)。
 */
export function useCountdown(cooldown: Ref<number>) {
  let timer: ReturnType<typeof setInterval> | null = null

  function stop(): void {
    if (timer === null) return
    clearInterval(timer)
    timer = null
  }

  function start(): void {
    stop()
    timer = setInterval(() => {
      cooldown.value -= 1
      if (cooldown.value <= 0) stop()
    }, 1000)
  }

  onScopeDispose(stop)
  return { start, stop }
}
