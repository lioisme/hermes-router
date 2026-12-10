/**
 * VANTAGE D6–D9 契约测试夹具(非用例文件)。
 *
 * 存在理由 = `vi.mock` 工厂被提升到模块图最前求值,无法闭合测试文件内的顶层
 * 变量 ⇒ 调用记录与目录夹具落在此处,由测试文件与被 mock 的 API 面共享同一实例。
 */
import { vi } from 'vitest'
import type { Mock } from 'vitest'

/** 显式标注是必需的:vitest 工程 `composite` 会计算导出面的声明类型,
 *  而 `vi.fn()` 的推断结果指向包内 chunk 路径(TS2742「不可移植」)。 */
/** 具名调用位而不是 `Record<string, Mock>`:索引签名在
 *  `noUncheckedIndexedAccess` 下把每次调用都变成「可能 undefined」⇒
 *  要么逐点 `!`(把类型洞铺满用例),要么把「有哪些调用位」这件事本身写成类型。 */
export interface HarnessCalls {
  directory: Mock
  start: Mock
  linkStart: Mock
  unbind: Mock
  refresh: Mock
  settings: Mock
  updateSettings: Mock
  toastSuccess: Mock
}

export const calls: HarnessCalls = {
  directory: vi.fn(),
  start: vi.fn(),
  linkStart: vi.fn(),
  unbind: vi.fn(),
  refresh: vi.fn(),
  settings: vi.fn(),
  updateSettings: vi.fn(),
  toastSuccess: vi.fn(),
}

/** 互联目录夹具:一已绑(acme)+ 一未绑定(other)(VO-11 联合视图形态)。
 *  行同时以**具名常量**导出:用例要的是「这一行」,不是「第 0 个元素」。 */
const acmeRow = {
  id: 'acme',
  display_name: 'Acme',
  icon_key: null,
  kind: 'builtin',
  enabled: true,
  linked: true,
  identity: {
    provider: 'acme',
    provider_account_id: '12345',
    provider_username: 'octocat',
    created_at: '2026-09-01T00:00:00Z',
    provider_email: 'octocat@acme.test',
    provider_created_at: 1_700_000_000,
    synced_at: 1_700_000_000,
  },
}

const otherRow = {
  id: 'other',
  display_name: 'Other',
  icon_key: null,
  kind: 'builtin',
  enabled: true,
  linked: false,
  identity: null,
}

export const linkedRow = acmeRow
export const unlinkedRow = otherRow
export const directoryRows = [acmeRow, otherRow]

/**
 * 目录响应级状态(OBSIDIAN_V2 要求⑩):`unbind_enabled` 位由服务端裁决下发,
 * 用例通过翻转本开关验证「关闭 ⇒ 解绑入口不出现」的结果级判据。
 */
export const dirState = { unbindEnabled: true }
