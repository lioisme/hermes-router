/**
 * 提供商 / 驱动 / 上游模型的**呈现名**单源（RADIUM_V1 D5）。
 *
 * 为什么单独成模块：
 *  ① 宪审 `CR6` 禁「manifest `display_name` 直穿」—— 驱动名必须走**驱动自带 i18n**
 *     （未命中才回落 manifest 原文），这条判断只能有一处实现，否则每个组件都要重写一遍；
 *  ② 同一概念的取词在 5 个组件里出现（卡片 / 详情 / 新建 / 面板 / 凭据），
 *     逐处 `?.display_name` = 第二份回落规则；
 *  ③ 取名轨与数据字段解耦：页面对 `ProviderInstance`/`ProviderDriver` 只问「叫什么」，
 *     不关心字段名（展示面术语与本仓键名可留的边界）。
 */
import type { DriverFormField, ProviderDriver, ProviderInstanceModel } from '@/api'
import { lang } from '@/locales'

interface DriverI18nDoc {
  display_name?: string
  description?: string
}

/** 解析驱动自带五语资源（坏 JSON / 缺语种 ⇒ null，调用方回落 manifest 原文）。 */
function i18nDoc(driver: ProviderDriver | null | undefined): DriverI18nDoc | null {
  if (!driver?.i18n) return null
  try {
    const parsed = JSON.parse(driver.i18n) as Record<string, DriverI18nDoc>
    return parsed[lang.value] ?? null
  }
  catch {
    return null
  }
}

/** 驱动展示名：驱动 i18n 优先（声明 = 实现），未命中回落 manifest。 */
export function driverName(driver: ProviderDriver | null | undefined): string {
  return i18nDoc(driver)?.display_name ?? driver?.display_name ?? ''
}

/** 驱动描述：同轨取词。 */
export function driverDescription(driver: ProviderDriver | null | undefined): string {
  return i18nDoc(driver)?.description ?? driver?.description ?? ''
}

/** 提供商展示名（平台命名，非驱动声明）。 */
export function providerName(instance: { display_name?: string | null } | null | undefined): string {
  return instance?.display_name ?? ''
}

/** 上游模型展示标题：唯一身份 = wire 锚（NOBELIUM D3 起展示名退役）。 */
export function upstreamModelTitle(model: ProviderInstanceModel): string {
  return model.vendor_model_id
}

/** 上游模型副标题：展示名退役后恒空串（保留调用面，避免调用点分叉）。 */
export function upstreamModelSubtitle(_model: ProviderInstanceModel): string {
  return ''
}

/** 驱动声明的表单字段默认值（`config` 的初值来源；声明序 = 写入序）。 */
export function defaultConfig(fields: readonly DriverFormField[]): Record<string, unknown> {
  const out: Record<string, unknown> = {}
  for (const f of fields) {
    if (f.default == null || f.default === '') continue
    out[f.key] = f.kind === 'multi_select'
      ? f.default.split(',').map(s => s.trim()).filter(Boolean)
      : f.default
  }
  return out
}

/** 必填校验（客户端先行；服务端仍 fail-closed 于「未声明键」）。返回缺失字段的**展示名**。 */
export function missingRequiredFields(
  fields: readonly DriverFormField[],
  config: Record<string, unknown>,
  i18nRaw?: string | null,
): string[] {
  let dict: Record<string, { label?: string }> = {}
  if (i18nRaw) {
    try {
      const doc = JSON.parse(i18nRaw) as Record<string, { form?: Record<string, { label?: string }> }>
      dict = doc[lang.value]?.form ?? {}
    }
    catch {
      dict = {}
    }
  }
  const out: string[] = []
  for (const f of fields) {
    if (!f.required) continue
    const v = config[f.key]
    const empty = v == null || (typeof v === 'string' && v.trim() === '') || (Array.isArray(v) && v.length === 0)
    if (empty) out.push(dict[f.key]?.label ?? f.label)
  }
  return out
}
