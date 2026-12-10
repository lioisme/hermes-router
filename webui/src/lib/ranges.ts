/**
 * 时间档位定义单源(SILICON_V1 D4/D10.4;不变量 V274「时间档词义一致」)。
 *
 * 存在理由(业主要求⑪「禁任何孤儿实现」):同一份 `RANGES` 数组此前在
 * `UsageTrendCard` / `RankingsPage` / `BillingPage` **三处各写一遍**,连键名
 * (`today`)与词面(`今天`)也各写一遍 —— 于是「图表档的词面必须与窗口语义同指」
 * 这条纪律没有单一声明位(业主第四十二次后令⑤:图表档应为「近 24 小时」,
 * 而窗口是**滚动 24 小时**,不是本地日历日「今天」)。
 *
 * 词面:图表语境一律 `usageKpi.range24h`(近 24 小时);`rangeToday`(今天)只服务
 * 「按自然日的非图表语境」—— 本模块不导出它,故图表语境结构上取不到「今天」。
 */
import type { MessageKey } from '@/locales'
import { localYmd } from '@/lib/format'

/** 图表语境时间档(全站闭集;新增档位必须同时给出词面与窗口语义) */
export type RangeKey = '24h' | '7d' | '30d' | '90d' | 'month' | '365d' | 'custom'

/** 档位 → 文案键(一名一义;`custom` = 自定义区间) */
export const RANGE_LABEL: Record<RangeKey, MessageKey> = {
  '24h': 'usageKpi.range24h',
  '7d': 'usageKpi.range7',
  '30d': 'usageKpi.range30',
  '90d': 'usageKpi.range90',
  'month': 'usageKpi.rangeMonth',
  '365d': 'ranking.rangeYear',
  'custom': 'usageKpi.rangeCustom',
}

/** 消费面的档位集合与展示序(序 = 声明序,禁重排) */
export const RANGE_ORDER: Record<'trend' | 'ranking' | 'billing' | 'analytics', readonly RangeKey[]> = {
  trend: ['24h', '7d', '30d', 'month', 'custom'],
  ranking: ['24h', '7d', '30d', '365d'],
  billing: ['24h', '7d', '30d', 'month', 'custom'],
  analytics: ['7d', '30d', '90d'],
}

export const HOUR_SECONDS = 3_600
export const DAY_SECONDS = 86_400

/** 档位是否为**滚动窗**(无对应本地日历日;现仅「近 24 小时」一档) */
export function isRollingRange(key: RangeKey): key is '24h' {
  return key === '24h'
}

/**
 * 「近 24 小时」滚动窗(UTC epoch 秒;`to` 排他 = 当前时刻)。
 * 末桶 = 当前小时 ⇒ 与 hour 粒度天然对齐;后端 `HOUR_MAX_WINDOW_SECS`(2 天)守卫不破。
 */
export function rollingWindowEpoch(nowMs: number = Date.now()): { from: number, to: number } {
  const to = Math.floor(nowMs / 1000)
  return { from: to - DAY_SECONDS, to }
}

/**
 * 自然日窗档位 → `[fromYmd, toYmd]`(本地日历日;日切界由后端按 `tz_offset_minutes`
 * 与 `tz_transitions` 归一)。`24h`(滚动)与 `custom` 返回 null —— 前者无日历日表达,
 * 后者的两框归调用方持有。
 */
export function calendarRangeYmd(key: RangeKey, today: Date = new Date()): [string, string] | null {
  const shift = (days: number): [string, string] => {
    const from = new Date(today)
    from.setDate(from.getDate() - days)
    return [localYmd(from), localYmd(today)]
  }
  switch (key) {
    case '7d':
      return shift(6)
    case '30d':
      return shift(29)
    case '90d':
      return shift(89)
    case '365d':
      return shift(364)
    case 'month': {
      const first = new Date(today.getFullYear(), today.getMonth(), 1)
      return [localYmd(first), localYmd(today)]
    }
    default:
      return null
  }
}
