import { ref, type Ref } from 'vue'
import type { SettingBound, SettingsNumericKey } from '@/api'
import { t, type MessageKey } from '@/locales'

/**
 * 数值设置域的运行时快照(HORIZON_V1 D5,REQ-03 / NM-35)。
 *
 * 事实源 = Rust `db::settings::GATEWAY_NUMERIC_BOUNDS ∪ account::settings::NUMERIC_BOUNDS`,
 * 经 `GET /admin/settings` 的 `bounds` 快照下发(同一张表还承担 reader 钳制与 PUT 校验)。
 * 消费面一律从这里取 `{min}/{max}/{default}`:
 * ① `boundHint` —— 「范围 / 默认值」类文案插值(词典不再复述数字);
 * ② `numericInvalid`/`fieldsInvalid` —— 提交前的本地预校验(禁第二份常量表);
 * ③ `inputMin/inputMax` —— 数字输入的 HTML 约束。
 * 缺 bounds(未升级后端)= 不猜数字:预校验放行、交由服务端 400 权威门禁。
 */
export interface NumericField {
  /** STACK_V1 FM-10:编辑缓冲即数值轨(`app/NumberInput` ⇒ `number | undefined`),
   *  旧「字符串缓冲 + `Number()`/`String()` 双向转换」退役。 */
  value: Ref<number | undefined>
  key: SettingsNumericKey
}

type BoundsMap = Partial<Record<SettingsNumericKey, SettingBound>>

export function useSettingsBounds() {
  const bounds = ref<BoundsMap>({})

  /** 装载快照(GET 与各 PUT 响应均带 `bounds`;域为编译期常量,重复赋值无害) */
  function applyBounds(next?: BoundsMap): void {
    if (next) bounds.value = next
  }

  function bound(key: SettingsNumericKey): SettingBound | undefined {
    return bounds.value[key]
  }

  /** 空输入(undefined)恒判无效:载荷必须带数,缺键在 PATCH 语义下 = 「不改」= 静默无效保存。
   *  无 bounds(未升级后端)⇒ 不猜数字:域交服务端 400 权威门禁,但「得是个数」这条不让。 */
  function numericInvalid(value: number | undefined, key: SettingsNumericKey): boolean {
    const b = bound(key)
    if (value === undefined || !Number.isInteger(value)) return true
    if (!b) return false
    return value < b.min || value > b.max
  }

  function fieldsInvalid(fields: NumericField[]): boolean {
    return fields.some(f => numericInvalid(f.value.value, f.key))
  }

  function boundHint(key: MessageKey, boundKey: SettingsNumericKey): string {
    const b = bound(boundKey)
    return b ? t(key, { min: b.min, max: b.max, default: b.default }) : t(key)
  }

  function inputMin(key: SettingsNumericKey): number | undefined {
    return bound(key)?.min
  }

  function inputMax(key: SettingsNumericKey): number | undefined {
    return bound(key)?.max
  }

  return {
    bounds,
    applyBounds,
    bound,
    numericInvalid,
    fieldsInvalid,
    boundHint,
    inputMin,
    inputMax,
  }
}
