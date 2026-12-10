/**
 * 渠道 User-Agent 形态判定(FORGE_V1 D3 前端单源)。
 *
 * 与后端 `hermes_router_drivers_trait::is_full_user_agent` 同式:trim 后非空、
 * 无控制字符、≤256 字节、至少含一个 `token/version` 段(`/` 分隔且两侧
 * 非空)。客户端校验仅作即时反馈,**裁决以服务端为准**。
 */
export function isFullUserAgent(ua: string): boolean {
  const v = ua.trim()
  if (v.length === 0 || v.length > 256) return false
  for (const ch of v) {
    if (ch < ' ' || ch === '\x7f') return false
  }
  const i = v.indexOf('/')
  return i > 0 && i < v.length - 1
}
