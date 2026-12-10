/**
 * STACK_V1 SD-01:`mailApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { toBool } from '../lib/snapshot'
import { qs, boolRow } from '../lib/request'
import type { BatchOp, BatchResult } from '../types'
import type { MailOutboxPage, MailOutboxPurgeEnvelope, MailTemplateSetDto, MailTemplateSlotRequest, MailTemplatePreviewDto, MailSenderDto, MailThemeSlotDto, MailTemplateBinding, MailTemplateSetsEnvelope, MailTemplateSetEnvelope, MailThemesEnvelope, MailTemplateBindingsEnvelope, MailTemplateBindingEnvelope, MailThemeContentDto, MailTemplateTestDto, MailSendersEnvelope, MailSenderEnvelope, SenderSecretDto, EmailDomainStatsDto } from '../types'

export const mailApi = {

  // ── TERRA_V1 D3/VM-04:投递记录与死信(只读分页 + 手动终态清理)──
  async mailOutbox(
    status: 'all' | 'queued' | 'sent' | 'dead',
    page = 1,
    pageSize = 20,
    signal?: AbortSignal,
  ): Promise<MailOutboxPage> {
    const { data } = await http.get<MailOutboxPage>(
      `${endpoints.adminMailOutbox}?${qs({ page, page_size: pageSize, status: status === 'all' ? undefined : status })}`,
      { signal },
    )
    return data
  },
  /** 清理超出保留窗的终态行(与小时级维护闸同常量;窗内死信仍可查) */
  async purgeMailOutbox(): Promise<number> {
    const { data } = await http.delete<MailOutboxPurgeEnvelope>(endpoints.adminMailOutboxPurge)
    return data.purged
  },
  /** UNTRISEPTIUM_V1 令④:邮箱域名分布(识别管理「邮箱识别」/邮件中心「邮箱分布」同源) */
  async emailDomainStats(signal?: AbortSignal): Promise<EmailDomainStatsDto> {
    const { data } = await http.get<EmailDomainStatsDto>(endpoints.adminMailEmailDomainStats, { signal })
    return data
  },

  // ---- mail template sets(ORBIT_V1 D3:多套模板单集生效)----
  async mailTemplateSets(signal?: AbortSignal): Promise<MailTemplateSetDto[]> {
    const { data } = await http.get<MailTemplateSetsEnvelope>(endpoints.adminMailTemplateSets, { signal })
    return data.sets
  },
  async mailTemplateSet(id: number, signal?: AbortSignal): Promise<MailTemplateSetDto> {
    const { data } = await http.get<MailTemplateSetEnvelope>(endpoints.adminMailTemplateSet(id), { signal })
    return data.set
  },
  async createMailTemplateSet(body: { name: string; description?: string }): Promise<MailTemplateSetDto> {
    const { data } = await http.post<MailTemplateSetEnvelope>(endpoints.adminMailTemplateSets, body)
    return data.set
  },
  async updateMailTemplateSet(id: number, body: { name?: string; description?: string }): Promise<MailTemplateSetDto> {
    const { data } = await http.patch<MailTemplateSetEnvelope>(endpoints.adminMailTemplateSet(id), body)
    return data.set
  },
  async deleteMailTemplateSet(id: number): Promise<void> {
    await http.delete(endpoints.adminMailTemplateSet(id))
  },
  /** 整槽 upsert(字段 null = 清除回落内置);写后热重建 */
  async upsertMailTemplateSlot(id: number, body: MailTemplateSlotRequest): Promise<MailTemplateSetDto> {
    const { data } = await http.patch<MailTemplateSetEnvelope>(endpoints.adminMailTemplateSetSlot(id), body)
    return data.set
  },
  // ── GRANITE_V1 D6/D7:内置主题库 + 场景级绑定(单活 activate/deactivate 退役)──
  async mailThemes(signal?: AbortSignal): Promise<string[]> {
    const { data } = await http.get<MailThemesEnvelope>(endpoints.adminMailThemes, { signal })
    return data.themes
  },
  async mailTemplateBindings(signal?: AbortSignal): Promise<MailTemplateBinding[]> {
    const { data } = await http.get<MailTemplateBindingsEnvelope>(endpoints.adminMailTemplateBindings, { signal })
    return data.bindings
  },
  /** 写场景绑定(target = builtin 主题 或 set 集合 id);写后热重建 */
  async putMailTemplateBinding(purpose: string, target: { kind: 'builtin' | 'set'; value: string }): Promise<MailTemplateBinding> {
    const { data } = await http.patch<MailTemplateBindingEnvelope>(endpoints.adminMailTemplateBindings, { purpose, target })
    return data.binding
  },
  // ── PRISM_V1 D7:内置主题治理(查看 / 实例化 / 一键恢复)──
  /** 内置主题 6 槽样例渲染(subject/html/txt;内置本体编译期嵌入不可变) */
  async mailThemeContent(theme: string, signal?: AbortSignal): Promise<MailThemeSlotDto[]> {
    const { data } = await http.get<MailThemeContentDto>(
      endpoints.adminMailThemeContent(theme), { signal },
    )
    return data.slots
  },
  /** 一键实例化:以主题样例种入新建自定义集(201 快照,创建即可编辑) */
  async instantiateMailTheme(theme: string): Promise<MailTemplateSetDto> {
    const { data } = await http.post<MailTemplateSetEnvelope>(endpoints.adminMailThemeInstantiate(theme))
    return data.set
  },
  /** 一键恢复内置:全场景重绑缺省主题(classic),写后热重建 */
  async restoreMailTemplateBindings(): Promise<MailTemplateBinding[]> {
    const { data } = await http.patch<MailTemplateBindingsEnvelope>(endpoints.adminMailTemplateBindingsRestore)
    return data.bindings
  },  /** 预览:该集合合并内置默认渲染(不落库不发送;样例码可指定) */
  async previewMailTemplateSet(id: number, body: { purpose: string; locale: string; code?: string; username?: string }): Promise<MailTemplatePreviewDto> {
    const { data } = await http.post<MailTemplatePreviewDto>(endpoints.adminMailTemplateSetPreview(id), body)
    return data
  },
  /** 试发:该集合合并模板 + 样例码真实发信(to 缺省自发自收) */
  async testMailTemplateSet(id: number, body: { purpose: string; locale: string; to?: string }): Promise<MailTemplateTestDto> {
    const { data } = await http.post<MailTemplateTestDto>(endpoints.adminMailTemplateSetTest(id), body)
    return data
  },

  // ── PORTAL_V3 D9:发件邮箱池(密码不出库;编辑留空 = 保留原密文)──
  async mailSenders(signal?: AbortSignal): Promise<MailSenderDto[]> {
    const { data } = await http.get<MailSendersEnvelope>(endpoints.adminMailSenders, { signal })
    return data.senders.map(s => ({ ...s, is_enabled: toBool(s.is_enabled) }))
  },
  async createMailSender(body: {
    label: string
    host: string
    port?: number
    username: string
    password: string
    from_address: string
    tls?: string
    is_enabled?: boolean
  }): Promise<MailSenderDto> {
    const { data } = await http.post<MailSenderEnvelope>(endpoints.adminMailSenders, body)
    return boolRow(data.sender)
  },
  // PINNACLE_V1 D6·F4:PATCH 三态(缺省 = 保留原值;行级启停单键补丁体可达)
  async updateMailSender(id: number, body: {
    label?: string
    host?: string
    port?: number
    username?: string
    /** 留空 = 保留原密文(D9) */
    password?: string
    from_address?: string
    tls?: string
    is_enabled?: boolean
  }): Promise<MailSenderDto> {
    const { data } = await http.patch<MailSenderEnvelope>(endpoints.adminMailSender(id), body)
    return boolRow(data.sender)
  },
  async deleteMailSender(id: number): Promise<void> {
    await http.delete(endpoints.adminMailSender(id))
  },
  /** 原生批量启停/删除(集合语句;部分成功契约)。 */
  async batchMailSenders(ids: number[], op: BatchOp): Promise<BatchResult> {
    const { data } = await http.post<BatchResult>(endpoints.adminMailSendersBatch, { ids, op })
    return data
  },
  /** 同步发测试信(缺省自发自收;失败 502 email_send_failed) */
  async testMailSender(id: number, to?: string): Promise<void> {
    await http.post(`${endpoints.adminMailSenderTest(id)}${qs({ to })}`)
  },
  // ZENITH D6:编辑态回显 SMTP 密码原文(未配置 404;主密钥缺失 503 secret_unavailable)
  async revealMailSenderPassword(id: number, signal?: AbortSignal): Promise<SenderSecretDto> {
    const { data } = await http.get<SenderSecretDto>(endpoints.adminMailSenderReveal(id), { signal })
    return data
  },
}
