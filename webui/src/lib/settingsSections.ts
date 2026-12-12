/**
 * 系统设置七分区（唯一声明面）。
 *
 * 页面壳（`ConsoleSettingsPage`）、Tab 路由与 i18n 动态键门禁共用本数组；
 * 新增分区只改这一处，词典 `consoleSettings.sections.*` 与门禁值域同步。
 */
export const SETTINGS_SECTIONS = ['site', 'auth', 'api', 'inference', 'billing', 'data', 'legal'] as const

export type SettingsSection = (typeof SETTINGS_SECTIONS)[number]
