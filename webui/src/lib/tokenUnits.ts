/**
 * Token 数量单位制式(纯前端偏好,与主题/语言同级)。
 *
 * 默认英文 K/M/B/T。中文制式按 10^4 分节:千 / 万 / 亿 / 万亿。
 * 该 ref 由 `formatQty`/`formatAxisQty` 直接读取,因此在模板/computed 中
 * 使用这些格式化函数的视图会随设置切换自动重渲。
 */
import { ref } from 'vue'
import { STORAGE_KEYS, localGet, localSet } from './storage'

export type TokenUnitMode = 'en' | 'zh'

const stored = localGet(STORAGE_KEYS.tokenUnits)

/** 运行期单位制式;缺省/非法值 = 英文。 */
export const tokenUnitMode = ref<TokenUnitMode>(stored === 'zh' ? 'zh' : 'en')

/** 切换并持久化;写不进只影响下次启动回落,不抛异常。 */
export function setTokenUnitMode(mode: TokenUnitMode): boolean {
  tokenUnitMode.value = mode
  return localSet(STORAGE_KEYS.tokenUnits, mode)
}
