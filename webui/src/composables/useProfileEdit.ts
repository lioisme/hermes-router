import { reactive } from 'vue'

/**
 * CLARITY_V1 D6(业主要求⑤):「账户 / 安全」自助编辑从设置页迁入个人资料页后的
 * 打开态单源 —— 与 `useConfirm` + `ConfirmHost` 同构(模块级状态 + 单一宿主弹层)。
 *
 * 为什么不把三份弹层直接写进 `UserProfilePage`:该页还要承载管理员只读视图,
 * 弹层与其 zod 表单(改名 / 两步换绑 / 改密)约 250 行,内联会把页面推成巨石组件;
 * 而复制一份到别处 = 第二份实现(VANTAGE VO-06 当初清算的正是这个形态)。
 */
export type ProfileEditKey = 'username' | 'email' | 'password'

export const profileEditState = reactive<Record<ProfileEditKey, boolean>>({
  username: false,
  email: false,
  password: false,
})

export function useProfileEdit() {
  function open(key: ProfileEditKey): void {
    profileEditState[key] = true
  }
  function close(key: ProfileEditKey): void {
    profileEditState[key] = false
  }
  return { open, close }
}
