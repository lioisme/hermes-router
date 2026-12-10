import { t, type MessageKey } from '@/locales'
import type { DriverTag } from '@/api'

/**
 * COPERNICIUM_V1 S02(G1-T1,WO-111 令⑥):驱动标签徽标**单源**。
 *
 * 契约:
 *  * 词面闭集 = `DriverTag` serde snake_case(后端 `DriverTag::as_str` 同源,
 *    矩阵 §2「标签」列/PM-05 门禁对账同用此词面);
 *  * 呈现律 = Badge 档、**不上品牌色**(DESIGN 语义令牌纪律;BARIUM
 *    `status.ts`/`httpStatusBadge` 同范式:纯函数矩阵 + spec 钉版);
 *  * 消费位 = DriverCard(驱动选择网格)+ ProviderConfigForm(详情位)。
 */
export const DRIVER_TAG_ORDER: readonly DriverTag[] = [
  'open',
  'private',
  'anonymous',
  'public_welfare',
]

const TAG_LABEL_KEYS: Record<DriverTag, MessageKey> = {
  open: 'provider.driverTags.open',
  private: 'provider.driverTags.private',
  anonymous: 'provider.driverTags.anonymous',
  public_welfare: 'provider.driverTags.publicWelfare',
}

export interface DriverTagVisual {
  key: DriverTag
  label: string
  /** Badge 语义档:开放 = secondary(可用性强调);其余属性词 = outline。 */
  variant: 'secondary' | 'outline'
}

export function driverTagBadge(tag: DriverTag): DriverTagVisual {
  return {
    key: tag,
    label: t(TAG_LABEL_KEYS[tag]),
    variant: tag === 'open' ? 'secondary' : 'outline',
  }
}

/** 按呈现序(开放→私有→匿名→公益)展开一驱动的标签徽标;声明序之外的值容错过滤。 */
export function driverTagBadges(tags: readonly DriverTag[] | null | undefined): DriverTagVisual[] {
  if (!tags || tags.length === 0) return []
  const present = new Set(tags)
  return DRIVER_TAG_ORDER.filter((k) => present.has(k)).map(driverTagBadge)
}
