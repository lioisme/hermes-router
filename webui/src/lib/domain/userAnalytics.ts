/**
 * 用户域分析的**呈现映射**纯函数(MAGNESIUM_V1 D5;业主令⑤)。
 *
 * 口径属事实:守恒、去重、补零全在服务端;本模块只把 DTO 折成图表组件的输入,
 * 让映射可单测(组件里零算术)。`label` 的 i18n 由调用方给(本模块不依赖词典)。
 */
import type { AdminUserAnalyticsDto } from '@/api'

export interface AnalyticsBarDatum {
  label: string
  value: number
}

/** 增长柱:x = 日(MM-DD),y = 当日新增人数。 */
export function growthItems(dto: AdminUserAnalyticsDto): AnalyticsBarDatum[] {
  return dto.growth.map(g => ({ label: g.date.slice(5), value: g.new_users }))
}

/** 活跃折线行:桶键 = 日,值键 = `active_users`。 */
export function activityRows(dto: AdminUserAnalyticsDto): Array<{ bucket: string, active_users: number }> {
  return dto.activity.map(a => ({ bucket: a.date, active_users: a.active_users }))
}

/** 邮箱三扇(已验证 / 未验证 / 未绑定)——未绑定也是正式一类。 */
export function emailSlices(
  dto: AdminUserAnalyticsDto,
  labels: { verified: string, unverified: string, unbound: string },
): AnalyticsBarDatum[] {
  return [
    { label: labels.verified, value: dto.email.with_email_verified },
    { label: labels.unverified, value: dto.email.with_email_unverified },
    { label: labels.unbound, value: dto.email.without_email },
  ]
}

/**
 * 第三方平台扇形(单位 = **绑定关系数**,不是互斥用户数)。
 * 同一用户可绑定多个平台 ⇒ 各扇之和 = Σ用户×平台绑定关系,卡内须注明可重叠;
 * 不加「未绑定」扇(未绑定不是绑定关系)。
 */
export function oauthItems(dto: AdminUserAnalyticsDto): AnalyticsBarDatum[] {
  return dto.oauth.providers.map(p => ({ label: p.label, value: p.users }))
}

/** 比率(分母 0 = 0,呈现层零 NaN)。 */
export function ratio(part: number, total: number): number {
  return total > 0 ? part / total : 0
}
