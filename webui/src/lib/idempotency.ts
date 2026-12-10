/**
 * 幂等键生成器(AMERICIUM_V1 D9;第九十二次业主令⑧)。
 *
 * `crypto.randomUUID()` **只在安全上下文可用**(HTTPS/localhost);本项目部署形态
 * 包含明文 HTTP + 局域网 IP(`webui/src/lib/copy.ts` 已记录同一事实)。非安全上下文
 * 下该方法为 `undefined`,直接调用抛 `TypeError`,经全局错误归一化渲染成
 * 「页面出现异常,请刷新后重试」——业主实报的凭证提交异常即此。
 *
 * 本函数是资金/凭证写幂等键的**唯一**入口:
 *  1. 安全上下文:优先 `crypto.randomUUID()`;
 *  2. 否则:`crypto.getRandomValues` + UUID v4 位运算(明文 HTTP 可用);
 *  3. 再否则:`Math.random` 兜底(幂等键只要求唯一,不要求密码学强度)。
 *
 * 业务面禁直接 `crypto.randomUUID`(源码扫描 spec 常驻)。
 */
export function newIdempotencyKey(): string {
  const c = typeof crypto !== 'undefined' ? crypto : undefined
  if (c && typeof c.randomUUID === 'function') {
    try {
      return c.randomUUID()
    }
    catch {
      // 极旧运行时/被策略禁用:落 v4 位运算
    }
  }
  const bytes = new Uint8Array(16)
  if (c && typeof c.getRandomValues === 'function') {
    c.getRandomValues(bytes)
  }
  else {
    for (let i = 0; i < 16; i++) bytes[i] = Math.floor(Math.random() * 256)
  }
  bytes[6] = (bytes[6]! & 0x0f) | 0x40
  bytes[8] = (bytes[8]! & 0x3f) | 0x80
  const hex = Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('')
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`
}
