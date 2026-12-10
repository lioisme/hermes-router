/// <reference types="vite/client" />

// OPAL_V1 D2(lucide 数据包无 types 字段/无 exports map,main 指向 CJS 而声明在
// dist/lucide.d.ts ⇒ TS 自动解析失败):显式 ambient 模块映射。
// 运行时由 Vite 按 module 字段(dist/esm/lucide.mjs)树摇加载,声明仅管类型。
declare module 'lucide' {
  export * from 'lucide/dist/lucide'
}

/**
 * NICKEL_V1 D6:项目版本(构建期注入;来源 = 仓根 `Cargo.toml` `[workspace.package].version`)。
 * `scripts/validation/project_version.mjs --check` 钉三侧等值。
 */
declare const __PROJECT_VERSION__: string
