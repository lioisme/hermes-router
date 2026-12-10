/**
 * OBSIDIAN_V2 D10(要求⑪):弹层宽度档位单源。
 *
 * 基座(`ui/dialog` 的弹层内容件)自带两档:窄屏满宽减边距 + 桌面缺省中档。
 * 调用方**只能**换 `sm:` 档 ⇒ 裸宽度类会在窄屏覆盖那条满宽兜底
 * (实测 375px 视口弹层宽度失控),故一律经本表取类。
 */
export const DIALOG_WIDTH = {
  sm: 'sm:max-w-sm',
  md: 'sm:max-w-md',
  lg: 'sm:max-w-lg',
  xl: 'sm:max-w-xl',
  '2xl': 'sm:max-w-2xl',
  '3xl': 'sm:max-w-3xl',
} as const

export type DialogWidth = keyof typeof DIALOG_WIDTH
