/**
 * 邀请链接单源(VELUM_V1 D10 / VANADIUM_V1 D5·后令④)。
 *
 * origin = **当前访问域**(`window.location.origin`),不读服务端配置 ——
 * 与 `INGRESS_LEGS` 同一条理由:多域名/反代下服务端猜 `Host` 必错,
 * 发件人所在域就是该被分享的域(DESIGN「接入面自证」节)。
 *
 * 形态 = **纯路径** `/invite/<码>`(第二十一次后令④:页面身份不藏查询串;
 * 邀请链接是全站最常被分享的一枚,必须可口述、可书签、无 `?`)。
 * `INVITE_KEY` 一名三用:路径段参数名、守卫搬运的查询键名、读取侧唯一键。
 */
export const INVITE_KEY = 'invite'

/** 旧形态常量名保留为别名(审计臂 VE-15a 与历史引用不至于凭空断链) */
export const INVITE_QUERY_KEY = INVITE_KEY

/** 码 → 注册页链接;`origin` 可注入(单测/e2e),缺省 = 当前访问域。 */
export function inviteLinkOf(code: string, origin: string = window.location.origin): string {
  return `${origin}/${INVITE_KEY}/${encodeURIComponent(code.trim())}`
}

/**
 * 从路由的 params 或 query 读回码(唯一读取位;非字符串/缺失 ⇒ 空串)。
 * 两形态同键名 ⇒ 拼装侧与读取侧不可能各自长出一个名字。
 */
export function inviteCodeOf(src: Record<string, unknown>): string {
  const v = src[INVITE_KEY]
  return typeof v === 'string' ? v.trim() : ''
}
