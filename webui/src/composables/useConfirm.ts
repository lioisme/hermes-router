import { reactive } from 'vue'

export interface ConfirmOptions {
  title: string
  /** 一句纯后果说明(UI_V4 D3);可省略 = 仅标题 + 按钮 */
  body?: string
  confirmText?: string
  cancelText?: string
  /** 危险操作（删除/撤销）：确认按钮使用 destructive 色 */
  destructive?: boolean
}

interface ConfirmState {
  open: boolean
  options: ConfirmOptions | null
}

export const confirmState = reactive<ConfirmState>({ open: false, options: null })

let pendingResolve: ((ok: boolean) => void) | null = null
/** 开框瞬间的焦点元素（程序化 AlertDialog 无触发器，关闭后需手动归还）。 */
let pendingOpener: HTMLElement | null = null
/** 开框轮次号:「延到一个宏任务再开框」与「作废」之间没有同步关系,需要一个可判的代次 */
let openSeq = 0

/**
 * 归还未答应的确认框(PALLADIUM_V1 D6,业主要求⑤「前端不该替每个页面保存状态」)。
 *
 * 本态是**模块级**的(单宿主 `ConfirmHost` 与 `useConfirm` 同构于 `lib/notify.ts` 的单发射器,
 * 这个形态是对的),错的是它的**生命周期**:换页时挂着的 `pendingResolve` 与弹层文本
 * 跟着活到下一个页面 ⇒ 用户在新页面看到一个属于旧页面的删除确认框。
 * 故由布局层(AppShell)在路径变化时调用本函数,一律按「取消」了结。
 */
export function resetConfirm(): void {
  openSeq += 1
  pendingOpener = null
  if (!confirmState.open && !pendingResolve) return
  confirmState.open = false
  confirmState.options = null
  pendingResolve?.(false)
  pendingResolve = null
}

/**
 * 了结当前确认框(ConfirmHost 的确认/取消两条腿的**唯一**入口)。
 * 模块级导出:状态机本体(`confirmState` / `pendingResolve`)本就住模块作用域,
 * 挂载层(ConfirmHost)与测试直接调它,不经 `useConfirm()` 包装。
 *
 * 关框与结算必须**同一个函数**:把 `confirmState.open = false` 留给 AlertDialog 的
 * `update:open` 回调会与 `pendingResolve` 的清空顺序耦合 —— 那正是 HARDEN T5.2
 * 「确认被吞、删除请求永不发出」的形状(本模块一次重构差点把它带回来)。
 */
export function settle(ok: boolean): void {
  confirmState.open = false
  confirmState.options = null
  pendingResolve?.(ok)
  pendingResolve = null
  const opener = pendingOpener
  pendingOpener = null
  // AlertDialog 关闭动画/焦点清理结束后再归还，避免被原语的 body 兜底覆盖。
  if (opener) {
    setTimeout(() => {
      if (opener.isConnected) opener.focus({ preventScroll: true })
    }, 250)
  }
}

/** 程序化 AlertDialog 的归还目标：优先把菜单项反查到其触发器（菜单关闭后菜单项即卸载）。 */
function resolveOpener(): HTMLElement | null {
  const el = document.activeElement instanceof HTMLElement ? document.activeElement : null
  if (!el) return null
  const menu = el.closest<HTMLElement>('[data-slot="dropdown-menu-content"], [role="menu"]')
  const menuId = menu?.id
  if (menuId) {
    const trigger = document.querySelector<HTMLElement>(`[aria-controls="${CSS.escape(menuId)}"]`)
    if (trigger) return trigger
  }
  return el
}

/** Promise 化确认框；由 App.vue 挂载的 ConfirmHost 渲染（AlertDialog 原语组合） */
export function useConfirm() {
  function ask(options: ConfirmOptions): Promise<boolean> {
    // 新的询问打断旧的：旧的按取消处理
    if (pendingResolve) {
      pendingResolve(false)
      pendingResolve = null
    }
    confirmState.options = options
    // 必须在同一次点击事件内取焦点：菜单关闭后菜单项即卸载，之后只剩 body。
    pendingOpener = resolveOpener()
    let token = 0
    const promise = new Promise<boolean>((resolve) => {
      pendingResolve = resolve
      // 异步打开（HARDEN_V1 T5.2）：从 DropdownMenuItem 的 click 同步 open
      // AlertDialog 会被同一次指针交互的菜单关闭事件立即 dismiss（竞态），
      // 延迟到下一个宏任务脱离该事件循环。
      token = ++openSeq
    })
    setTimeout(() => {
      // 迟到的开框必须判代次:期间被换页复位或被新询问打断 ⇒ 不得把作废的框再打开。
      if (token === openSeq && pendingResolve) confirmState.open = true
    }, 0)
    return promise
  }

  return { ask, settle }
}
