/**
 * 识别域适配器（IODINE_V1 D5；第八十三次业主令④）。
 *
 * 令④：「客户端识别与模型厂商识别除数据外完全一致」—— 两个 domain 的
 * 列集/列序/列宽/开关位置/菜单/页级动作/表单布局全部由
 * `IdentificationPanel` 单实现承载；本文件只做**数据与语法**映射：
 *   * client: `ua_pattern` + `contains:`/`prefix:`；
 *   * vendor: `match_pattern` + `starts:`/`dot:`（`,` 分段）。
 *
 * 禁在面板里写 `if (domain === ...)` 的布局分支；domain 差异只准出现在
 * adapter 的字段名、校验谓词、图标槽与文案键。
 */
import {
  clientWhitelistApi,
  emailDomainRulesApi,
  modelVendorRulesApi,
  type ClientWhitelistItem,
  type EmailDomainRuleItem,
  type ModelVendorRuleItem,
} from '@/api'
import type { MessageKey } from '@/locales'

export type IdentificationDomain = 'client' | 'vendor' | 'email'
export type IdentificationOp = 'enable' | 'disable' | 'delete'

export interface IdentificationRow {
  id: number
  name: string
  displayName: string
  pattern: string
  priority: number
  isActive: boolean
  builtin: boolean
  color: string | null
  createdAt: number
}

export interface IdentificationInput {
  name: string
  displayName: string
  pattern: string
  priority: number
  color: string | null
}

export type IdentificationPatch = Partial<IdentificationInput> & { isActive?: boolean }

export interface IdentificationLabels {
  title: MessageKey
  subtitle?: MessageKey
  sync: MessageKey
  syncDone: MessageKey
  empty: MessageKey
  createTitle: MessageKey
  editTitle: MessageKey
  invalidName: MessageKey
  invalidPattern: MessageKey
  invalidDisplay: MessageKey
  deleteConfirmTitle: MessageKey
  deleteConfirmBody: MessageKey
  deleteBuiltinBody: MessageKey
}

/** MOSCOVIUM_V1 D8(令⑧):批量逐项诚实契约(后端不存在 id = ok:false;B3 根修) */
export interface IdentificationBatchResult {
  items: { id: string | number, ok: boolean, error?: string }[]
  affected: number
}

export interface IdentificationAdapter {
  domain: IdentificationDomain
  /** 图标槽:client = BrandIcon；vendor = ModelIcon；email = 邮件图标 */
  icon: 'brand' | 'model' | 'email'
  labels: IdentificationLabels
  patternPlaceholderKey?: MessageKey
  validatePattern(value: string): boolean
  list(signal?: AbortSignal): Promise<IdentificationRow[]>
  create(input: IdentificationInput): Promise<IdentificationRow>
  update(id: number, patch: IdentificationPatch): Promise<IdentificationRow>
  remove(id: number): Promise<void>
  batchOp(ids: number[], op: IdentificationOp): Promise<IdentificationBatchResult>
  /** 可用的数据种子恢复动作；不得重写历史调用分类。 */
  sync?(): Promise<{ count: number }>
}

function fromClient(item: ClientWhitelistItem): IdentificationRow {
  return {
    id: item.id,
    name: item.name,
    displayName: item.display_name,
    pattern: item.ua_pattern,
    priority: item.priority,
    isActive: item.is_active,
    builtin: item.builtin,
    color: item.color,
    createdAt: item.created_at,
  }
}

function fromVendor(item: ModelVendorRuleItem): IdentificationRow {
  return {
    id: item.id,
    name: item.name,
    displayName: item.display_name,
    pattern: item.match_pattern,
    priority: item.priority,
    isActive: item.is_active,
    builtin: item.builtin,
    color: item.color,
    createdAt: item.created_at,
  }
}

function fromEmail(item: EmailDomainRuleItem): IdentificationRow {
  return {
    id: item.id,
    name: item.name,
    displayName: item.display_name,
    pattern: item.match_pattern,
    priority: item.priority,
    isActive: item.is_active,
    builtin: item.builtin,
    color: item.color,
    createdAt: item.created_at,
  }
}

const NAME_RE = /^[a-z0-9-]{1,64}$/

export const clientIdentification: IdentificationAdapter = {
  domain: 'client',
  icon: 'brand',
  labels: {
    title: 'clientWhitelist.title',
    sync: 'clientWhitelist.restoreAction',
    syncDone: 'clientWhitelist.restoreSuccess',
    empty: 'clientWhitelist.empty',
    createTitle: 'clientWhitelist.createTitle',
    editTitle: 'clientWhitelist.editTitle',
    invalidName: 'clientWhitelist.invalidName',
    invalidPattern: 'clientWhitelist.invalidPattern',
    invalidDisplay: 'clientWhitelist.invalidDisplay',
    deleteConfirmTitle: 'clientWhitelist.deleteConfirmTitle',
    deleteConfirmBody: 'clientWhitelist.deleteConfirmBody',
    deleteBuiltinBody: 'identification.deleteBuiltinBody',
  },
  validatePattern: value => /^(contains|prefix):.+/.test(value.trim()),
  async list(signal) {
    return (await clientWhitelistApi.list(signal)).map(fromClient)
  },
  async create(input) {
    return fromClient(await clientWhitelistApi.create({
      name: input.name,
      display_name: input.displayName,
      ua_pattern: input.pattern,
      priority: input.priority,
      color: input.color,
    }))
  },
  async update(id, patch) {
    return fromClient(await clientWhitelistApi.update(id, {
      display_name: patch.displayName,
      ua_pattern: patch.pattern,
      priority: patch.priority,
      color: patch.color,
      is_active: patch.isActive,
    }))
  },
  async remove(id) {
    await clientWhitelistApi.remove(id)
  },
  async batchOp(ids, op) {
    return clientWhitelistApi.batchOp(ids, op)
  },
  async sync() {
    const r = await clientWhitelistApi.restore()
    return { count: r.created }
  },
}

export const vendorIdentification: IdentificationAdapter = {
  domain: 'vendor',
  icon: 'model',
  labels: {
    title: 'modelVendorRules.title',
    subtitle: 'modelVendorRules.subtitle',
    sync: 'modelVendorRules.restoreAction',
    syncDone: 'modelVendorRules.restoreSuccess',
    empty: 'modelVendorRules.empty',
    createTitle: 'modelVendorRules.createTitle',
    editTitle: 'modelVendorRules.editTitle',
    invalidName: 'modelVendorRules.invalidName',
    invalidPattern: 'modelVendorRules.invalidPattern',
    invalidDisplay: 'modelVendorRules.invalidDisplay',
    deleteConfirmTitle: 'modelVendorRules.deleteConfirmTitle',
    deleteConfirmBody: 'modelVendorRules.deleteConfirmBody',
    deleteBuiltinBody: 'identification.deleteBuiltinBody',
  },
  validatePattern: (value) => {
    const pattern = value.trim()
    return pattern.length > 0 && pattern.split(',').every((seg) => {
      const at = seg.indexOf(':')
      if (at <= 0) return false
      const mode = seg.slice(0, at).trim()
      const needles = seg.slice(at + 1)
      return (mode === 'starts' || mode === 'dot')
        && needles.split('|').every(n => n.trim().length > 0)
    })
  },
  async list(signal) {
    return (await modelVendorRulesApi.list(signal)).map(fromVendor)
  },
  async create(input) {
    return fromVendor(await modelVendorRulesApi.create({
      name: input.name,
      display_name: input.displayName,
      match_pattern: input.pattern,
      priority: input.priority,
      color: input.color,
    }))
  },
  async update(id, patch) {
    return fromVendor(await modelVendorRulesApi.update(id, {
      display_name: patch.displayName,
      match_pattern: patch.pattern,
      priority: patch.priority,
      color: patch.color,
      is_active: patch.isActive,
    }))
  },
  async remove(id) {
    await modelVendorRulesApi.remove(id)
  },
  async batchOp(ids, op) {
    return modelVendorRulesApi.batchOp(ids, op)
  },
  async sync() {
    const r = await modelVendorRulesApi.restore()
    return { count: r.created }
  },
}

export const emailIdentification: IdentificationAdapter = {
  domain: 'email',
  icon: 'email',
  labels: {
    title: 'emailDomainRules.title',
    sync: 'emailDomainRules.sync',
    syncDone: 'emailDomainRules.syncDone',
    empty: 'emailDomainRules.empty',
    createTitle: 'emailDomainRules.createTitle',
    editTitle: 'emailDomainRules.editTitle',
    invalidName: 'emailDomainRules.invalidName',
    invalidPattern: 'emailDomainRules.invalidPattern',
    invalidDisplay: 'emailDomainRules.invalidDisplay',
    deleteConfirmTitle: 'emailDomainRules.deleteConfirmTitle',
    deleteConfirmBody: 'emailDomainRules.deleteConfirmBody',
    deleteBuiltinBody: 'identification.deleteBuiltinBody',
  },
  validatePattern: (value) => {
    const pattern = value.trim()
    return pattern.length > 0 && pattern.split(',').every((seg) => {
      const at = seg.indexOf(':')
      if (at <= 0) return false
      const mode = seg.slice(0, at).trim()
      const needles = seg.slice(at + 1)
      return (mode === 'exact' || mode === 'suffix' || mode === 'contains')
        && needles.split('|').every(n => n.trim().length > 0)
    })
  },
  async list(signal) {
    return (await emailDomainRulesApi.list(signal)).map(fromEmail)
  },
  async create(input) {
    return fromEmail(await emailDomainRulesApi.create({
      name: input.name,
      display_name: input.displayName,
      match_pattern: input.pattern,
      priority: input.priority,
      color: input.color,
    }))
  },
  async update(id, patch) {
    return fromEmail(await emailDomainRulesApi.update(id, {
      display_name: patch.displayName,
      match_pattern: patch.pattern,
      priority: patch.priority,
      color: patch.color,
      is_active: patch.isActive,
    }))
  },
  async remove(id) {
    await emailDomainRulesApi.remove(id)
  },
  async batchOp(ids, op) {
    return emailDomainRulesApi.batchOp(ids, op)
  },
  async sync() {
    const r = await emailDomainRulesApi.restore()
    return { count: r.created }
  },
}

export const IDENTIFICATION_ADAPTERS: Record<IdentificationDomain, IdentificationAdapter> = {
  client: clientIdentification,
  vendor: vendorIdentification,
  email: emailIdentification,
}

export function validIdentificationName(value: string): boolean {
  return NAME_RE.test(value.trim())
}
