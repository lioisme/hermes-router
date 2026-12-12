/**
 * 卡宽轨道单源(PALLADIUM_V1 D5 · 不变量 V80「一卡一骨架」)。
 *
 * 为什么需要这一档:设置面 18 张卡历史上各写各的宽度 —— 同页见到
 * `max-w-2xl` / `max-w-xl` / `max-w-4xl` / `max-w-5xl` 四种,于是「一屏三种密度」
 * (IRIDIUM D8 业主点名要治的形状)在管理台设置页原样复发。宽度是**版面契约**而不是
 * 每卡的自由发挥,故收成一档:设置面所有卡同宽(896px),不再按内容分叉。
 * `roster` 保留为语义别名,值与 `settings` 相同,避免全站消费点无意义改名。
 *
 * ⚠ 字面量必须是**完整候选串**(Tailwind 只扫完整串,拼接 = 产物零规则,
 * CHROMA_V1 §13.2 第 2 条在册教训):本文件里写的就是最终 class,消费方 `:class="CARD_W.settings"`。
 */
export const CARD_W = {
  /** 设置面统一卡宽(表单/开关/多列登记卡同轨) */
  settings: 'max-w-4xl',
  /** 语义别名:含多列清单的登记卡;与 settings 同宽 */
  roster: 'max-w-4xl',
} as const

export type CardWidth = keyof typeof CARD_W

/**
 * 开关组容器(PALLADIUM D5):行线与「首末行不吃额外留白」的补偿归**容器**管,
 * 于是 `SettingsSwitchRow` 自己只写一份 `py-3`,不必每行再挂 `first:/last:` 臂。
 * (旧形态把补偿写在四组各一份的行上 = 四处同规则,改一处漏三处。)
 */
export const SWITCH_GROUP = 'flex flex-col divide-y [&>*:first-child]:pt-0 [&>*:last-child]:pb-0'
