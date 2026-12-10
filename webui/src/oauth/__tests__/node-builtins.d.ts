// HORIZON D6(V-5) reconciliation spec 专用:最小 node 内建模块类型面。
// WHY:webui 是纯浏览器工程,未安装 @types/node;而 icon-assets.spec.ts
// 需在 vitest(node 运行时)读取仓库 rust 声明面(lib.rs 模块 ∩
// OAuthProviderRegistration 注册桩)来推导内建 OAuth 提供商清单,
// 以规避宪法审计 N5(提供商名面字面量禁入 webui/src)。
// 仅声明该 spec 实际用到的函数签名;若日后安装 @types/node,
// 本文件的同名环境声明会以重载合并方式兼容,可整体删除。
declare module 'node:fs' {
  export function readFileSync(path: string, encoding: BufferEncoding): string
}
declare module 'node:path' {
  export function dirname(path: string): string
  export function join(...segments: string[]): string
}
declare module 'node:url' {
  export function fileURLToPath(url: string): string
}
