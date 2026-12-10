/**
 * 表格指标契约单源(OBSIDIAN_V1 D1;业主要求①③⑬)。
 *
 * 解决的问题:此前 27 张表的列「有哪些、什么序、什么宽、用什么单元件」全部硬编码在
 * 各自 template 里,导致同一指标在不同界面顺序割裂(实测:同一份钱包流水在
 * UsersPage 钱包弹层与 WalletPage 的列序完全相反),且 Token/延迟被拆成多列。
 *
 * 三条不变量:
 *  1. **指标相对序唯一** —— requests → tokens → successRate → latency → cost(GALLIUM D11:price 死指标退役),
 *     任何表只能取子序列,不得重排(见 METRIC_RUN)。
 * 2. **一个指标一列** —— `tokens` 与 `latency` 各为单一指标,输入/输出/缓存与
 *     首 Token 只能经悬停/轻点展开 ⇒ 拆列在类型上不可表达。
 *  3. **结构列按表型归位** —— 时间序台账(ledger)时间列首,实体表(entity)时间列尾,
 *     勾选列恒首、操作列恒尾。
 */
import type { MessageKey } from '@/locales'
import type { ColumnTier } from '../columns'

/** 指标与结构列的闭集标识。 */
export type MetricKey =
  | 'check'
  | 'time'
  | 'identity'
  | 'attribute'
  | 'requests'
  | 'tokens'
  | 'successRate'
  | 'latency'
  | 'cost'
  | 'status'
  | 'action'

/**
 * 指标族唯一顺序(业主要求③的本体)。跨表一致性只由这一行保证。
 * PROMETHIUM_V1 D1(业主第五十五次令④)改判序:requests → successRate → tokens
 * → cost → latency —— 台账阅读序 = 先用量、再费用、后延迟(诊断值殿后);
 * 榜首/日粒度聚合面取前四(requests/successRate/tokens/cost),两面皆本序子序列。
 */
export const METRIC_RUN = [
  'requests',
  'successRate',
  'tokens',
  'cost',
  'latency',
] as const satisfies readonly MetricKey[]

/** 表型:时间序台账 / 名称序实体表。 */
export type TableArchetype = 'ledger' | 'entity'

/**
 * 各表型的完整列序;页面表头序列必须是对应数组的**子序列**。
 * `identity` = 实体主标识(名称 / 提供商 ID / 上游模型 ID);
 * `attribute` = 描述性属性(邮箱 / IP / 归属 / 备注 / 面值)。
 *
 * **BARIUM_V1 D4(第一百零九次业主令 TG09)改判**:请求台账(ledger 型)的
 * `status` 从指标族之后移至 **identity(模型)之后** —— 状态徽标列置于模型与
 * Key 之间(TERMS §25);实体表(entity 型)不变。
 */
export const TABLE_ORDERS: Record<TableArchetype, readonly MetricKey[]> = {
  ledger: ['time', 'identity', 'status', 'attribute', ...METRIC_RUN, 'action'],
  entity: ['check', 'identity', 'attribute', ...METRIC_RUN, 'time', 'status', 'action'],
}

/** 返回该表型下某列的序号(断言与排序用)。 */
export function metricIndex(archetype: TableArchetype, key: MetricKey): number {
  return TABLE_ORDERS[archetype].indexOf(key)
}

/**
 * 详情面的类型分组(GERMANIUM_V1 D3 / V158,业主令①「所有指标按类型整理分类排序」)。
 *
 * 表列只有**相对序**(`METRIC_RUN`),详情弹窗却曾把 16 枚取值平铺成一列 ——
 * 同一类事实(时效 / 计量 / 成本)彼此不相邻,读的人得自己归类。这里补上缺失的
 * 那一根轴:组序唯一由本数组决定,组内序沿用 `METRIC_RUN` 的同类相对序。
 *
 * 与 `TERMS.md §13` 的分组一一对应(计量 / 时效 / 成本 / 终态与责任 / 上下文);
 * 新增指标必须先在此登记,否则 `metrics.spec` 的「每个取值行都要落组」判据红。
 */
export const DETAIL_GROUP_ORDER = [
  'identity',
  'attribution',
  'metering',
  'timing',
  'cost',
  'quality',
  'context',
] as const

export type DetailGroup = (typeof DETAIL_GROUP_ORDER)[number]

/** 组题文案键(单源;页面不得各写一份标题)。 */
export const DETAIL_GROUP_LABEL: Record<DetailGroup, MessageKey> = {
  identity: 'metrics.groupIdentity',
  attribution: 'metrics.groupAttribution',
  metering: 'metrics.groupMetering',
  timing: 'metrics.groupTiming',
  cost: 'metrics.groupCost',
  quality: 'metrics.groupQuality',
  context: 'metrics.groupContext',
}

/**
 * 校验详情面里 `KvGroup` 标题条的出现序:必须是 `DETAIL_GROUP_ORDER` 的**子序列**
 * (允许某组在该面缺位,不允许重排、不允许重复)。返回首个违例描述。
 */
export function firstDetailGroupViolation(groups: readonly string[]): string | null {
  let prev = -1
  let prevKey: string | null = null
  for (const g of groups) {
    const at = (DETAIL_GROUP_ORDER as readonly string[]).indexOf(g)
    if (at < 0) return `unregistered-group:${g}`
    if (at < prev) return `out-of-order:${prevKey}->${g}`
    if (at === prev) return `duplicate-group:${g}`
    prev = at
    prevKey = g
  }
  return null
}

/**
 * 判定列序是否为目标表型序的子序列(纯函数,供单测与 e2e 共用)。
 * 返回首个违例的描述,合法则返回 null。
 */
export function firstOrderViolation(
  archetype: TableArchetype,
  keys: readonly MetricKey[],
): string | null {
  let prev = -1
  let prevKey: MetricKey | null = null
  for (const key of keys) {
    const at = metricIndex(archetype, key)
    if (at < 0) return `unknown-column:${key}`
    if (at < prev) return `out-of-order:${prevKey}->${key}`
    prev = at
    prevKey = key
  }
  return null
}

/** 指标列标签单源(业主要求③「同一指标一个称呼」;术语按 docs/TERMS.md)。 */
export const METRIC_LABEL = {
  time: 'metrics.time',
  requests: 'metrics.requests',
  tokens: 'metrics.tokens',
  successRate: 'metrics.successRate',
  latency: 'metrics.latency',
  cost: 'metrics.cost',
  status: 'metrics.status',
} as const satisfies Partial<Record<MetricKey, string>>

/**
 * 指标 → 允许列档(LUMEN D3,业主要求②)。
 *
 * 同一指标在任何表都必须取登记档:档位携带**对齐**与宽度,换档即换观感
 * (`num` 右对齐 + tabular-nums / `badge` 可省略 / `state` 仅一枚开关)。
 * 数组形态存在只有一个理由 —— 「状态」一名下确有「徽标」与「行内启停开关」两种
 * 合法取值位,二者对齐同为左起、档宽不同,故同列名允许两档;`text`(左对齐长文本)
 * 不在任何指标档的许可集内。
 */
export const METRIC_TIER: Partial<Record<MetricKey, readonly ColumnTier[]>> = {
  time: ['datetime', 'date'],
  requests: ['num'],
  // EUROPIUM_V1 D5:三格在**请求台账**走 `metric` 双行度量档(恒双行多值,单行 num 装不下);
  // 其余聚合面(上游模型/门户日明细)仍取单行 `num` —— 同一指标两种合法载体。
  tokens: ['num', 'metric'],
  successRate: ['num'],
  latency: ['num', 'metric'],
  cost: ['num', 'metric'],
  status: ['badge', 'state'],
  action: ['action'],
  check: ['check'],
}
