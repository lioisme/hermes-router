import type { MessageKey } from '@/locales'
import { t } from '@/locales'
import { notifyErrorText, notifySuccess } from '@/lib/notify'

/**
 * PINNACLE_V1 D6·F9:复制反馈复位时长单源(旧 Settings 1500ms / RedeemCodes
 * 2000ms 双档收敛为一;复制成功反馈一律 toast(`common.copied`),按钮态切换
 * 仅作为图标反馈,时长恒取本常量)。
 */
export const COPY_RESET_MS = 2000

/**
 * 剪贴板写入:**能力探测 + 旧路径兜底**。
 *
 * 为什么必须有旧路径:`navigator.clipboard` **只在安全上下文存在**
 * (HTTPS / localhost)。本项目的部署形态是明文 HTTP + 局域网 IP
 * (`http://192.0.2.10:2017`),此时 `navigator.clipboard` 恒 `undefined`
 * ⇒ 旧形 `await navigator.clipboard.writeText(text)` 直接抛
 * `TypeError: Cannot read properties of undefined` ⇒ **复制恒失败**,
 * 且该原生异常经错误归一化被渲染成「页面出现异常,请刷新后重试」
 * (FULLVALIDATION_V1 D1 · 2026-10-16 NAS 实测:邀请页「复制邀请链接」
 * 弹两条互相矛盾的吐司 =「复制失败,请手动选择复制。」+「页面出现异常…」)。
 *
 * 兜底形态 = 临时 `textarea` + `document.execCommand('copy')`:
 * 明文 HTTP 下**复制真正可用**,不再依赖安全上下文。
 *
 * WO-111 G12(令⑳)根因结论:**生产恒走本兜底轨,而该轨此前在真浏览器零执行**
 * (e2e 绑 127.0.0.1 = 安全上下文恒走主路径,单测纯 mock execCommand —— jsdom 无
 * selection/focus/user activation 语义),且旧实现缺 `focus()`:非聚焦元素在
 * Firefox/WebKit 与对话框焦点受限场景下 select() 不入文档选区 ⇒ execCommand
 * 复制空/false = 业主所见「复制按钮无效」。根修三件:① `focus()` + 焦点还原;
 * ② textarea 挂进当前 `[role="dialog"]` 容器(焦点陷阱只把焦点拉回容器内,
 * 容器内 focus 不被没收,selection 得以保持);③ try/finally 清理(异常路径
 * 不残留游离 textarea)。安全上下文拒绝分支的 await 后 execCommand(丢手势)在
 * Safari 属理论窗口:权限拒绝即拒(远短于 5s 瞬态激活窗),留痕不另造机器。
 */
async function writeClipboard(text: string): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text)
      return true
    }
    catch {
      // 权限被拒 / 窗口失焦 / 非安全上下文:落旧路径再试一次(不把控制权交给调用方)
    }
  }
  return legacyCopy(text)
}

/** 旧路径:临时 textarea 选中 + `execCommand('copy')`,用后立即摘除。 */
function legacyCopy(text: string): boolean {
  if (typeof document === 'undefined') return false
  const prev = document.activeElement instanceof HTMLElement ? document.activeElement : null
  const ta = document.createElement('textarea')
  ta.value = text
  ta.setAttribute('readonly', '')
  ta.style.position = 'fixed'
  ta.style.top = '-1000px'
  ta.style.opacity = '0'
  // 挂载点:优先当前对话框容器 —— 焦点陷阱(reka-ui)监听 focusin 并把焦点拉回
  // trap 容器;textarea 挂容器内则 focus 不出陷阱射程,select() 的选区得以保持。
  const dialog = prev?.closest('[role="dialog"]') ?? document.body
  dialog.appendChild(ta)
  try {
    ta.focus({ preventScroll: true })
    ta.select()
    ta.setSelectionRange(0, text.length)
    return document.execCommand('copy')
  }
  catch {
    return false
  }
  finally {
    ta.remove()
    prev?.focus({ preventScroll: true })
  }
}

/**
 * CLARITY_V1 D4(要求③引导正文要能「一键复制示例」):剪贴板写入 + 反馈单源。
 *
 * 此前五处各写一份:成功键三种、失败键四种,且 `ApiKeysPage` 把「取密钥」与
 * 「写剪贴板」放进同一个 try ⇒ 剪贴板被拒会误报成网络错误(UserProfilePage
 * OBSIDIAN_V1 D9 已点名过这个类别 C 形态)。失败与网络错误分码从这里开始结构性
 * 不可能写错:本函数**永不抛**,返回值只表达「是否已复制到剪贴板」。
 *
 * FULLVALIDATION_V1 D1:失败轨改走 `notifyErrorText`(**只出具体文案**)——
 * 剪贴板被拒是本地操作失败,不是 HTTP 失败、也不是「页面异常」;旧形把原生
 * TypeError 交给 `notifyError(e, …)`,后者经归一化把 `kind:'client'` 渲染成
 * 描述行「页面出现异常,请刷新后重试」⇒ 一次复制失败弹两条矛盾文案。
 */
export async function copyText(
  text: string,
  opts: { okKey?: MessageKey, failKey?: MessageKey } = {},
): Promise<boolean> {
  const ok = await writeClipboard(text)
  if (ok) {
    notifySuccess(opts.okKey ?? 'common.copied')
    return true
  }
  notifyErrorText(t(opts.failKey ?? 'common.copyFailed'))
  return false
}
