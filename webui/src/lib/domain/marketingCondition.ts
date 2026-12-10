/**
 * 营销条件载荷构造(单源):一个门槛 = 一个原子条件。
 *
 * 契约:
 *  * `multi_select` 是唯一集合参数形态(一条件内数组,如邀约平台集合);
 *  * 其余字段(text/integer/select/boolean)一律标量 —— 多值 = 多个门槛。
 *
 * 旧形态把标量字段标成 repeatable、前端提交数组,与后端标量 `Params` 冲突,
 * 导致 GitHub Star 等门槛无法创建;本函数把该契约钉在类型层。
 */
import type { MarketingDriverManifestDto, MarketingFieldDto } from '@/api'

export function isSetField(field: MarketingFieldDto): boolean {
  return field.input === 'multi_select'
}

export function buildConditionParams(
  driver: MarketingDriverManifestDto,
  single: Record<string, unknown>,
  repeats: Record<string, string[]>,
): Record<string, unknown> {
  const params: Record<string, unknown> = {}
  for (const field of driver.fields) {
    if (isSetField(field)) {
      const values = (repeats[field.key] ?? []).filter(Boolean)
      if (values.length) params[field.key] = field.numeric ? values.map(Number) : values
      continue
    }
    const raw = single[field.key]
    if (raw === '' || raw === undefined || raw === null) continue
    params[field.key] = field.input === 'integer' || field.numeric
      ? Number(raw)
      : field.input === 'boolean'
        ? Boolean(raw)
        : raw
  }
  return params
}
