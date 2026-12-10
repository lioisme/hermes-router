/**
 * 编辑表单字段序单源(TERBIUM_V1 D4,第六十三次业主令⑬「合理整理统一所有的表单…
 * 数据指标的顺序」)。
 *
 * 表格列序已有单源(`lib/metrics.ts::METRIC_RUN`/`TABLE_ORDERS`),详情组序已有
 * `DETAIL_GROUP_ORDER`;本模块补**表单轴** —— 编辑页 `FieldLabel` 字段的出现序
 * 必须 = 本数组的**子序列**(允许缺位/条件字段,不允许重排,不允许重复)。
 *
 * 分组原则(跨表单恒定,TERBIUM D4 登记):**身份 → 描述 → 规格/策略 → 计费/价格
 * → 状态开关**。字段序 = 该原则在具体表单上的实例化;新增字段先在此登记。
 *
 * 菜单(DropdownMenu)条目序约定一并登记:**查看 → 复制 → 编辑 → 删除**(destructive
 * 殿后);页面行菜单按此相对序排列,同族条目(如两种复制)内部不判。
 */

/** 表单域闭集(与编辑页一一对应;FERRUM_V1 D3:原 `provider` 域随提供商编辑页退役)。 */
export type FormDomain = 'platformModel'

/** 表单域 → 字段 i18n 键序(声明序 = 期望出现序;页面取子序列,同键多次出现合法
 *  —— 弹层/子表行复用同一字段标签,按**首现位置**比较)。 */
export const FORM_FIELD_ORDER: Record<FormDomain, readonly string[]> = {
  platformModel: [
    'virtualModels.fieldName',
    'virtualModels.fieldDescription',
    'virtualModels.fieldContextWindow',
    'virtualModels.fieldMaxOutputTokens',
    // 元数据组:显式厂商 → 输入/输出模态 → 标签(唯一候选集 = 公共标签库)
    'virtualModels.fieldVendor',
    'virtualModels.fieldInputModalities',
    'virtualModels.fieldOutputModalities',
    'virtualModels.fieldTags',
    'virtualModels.fieldPolicy',
    'virtualModels.fieldInputPrice',
    'virtualModels.fieldOutputPrice',
    'virtualModels.fieldCachePrice',
    'virtualModels.fieldPricingMode',
    'virtualModels.fieldPricePerRequest',
    // LAWRENCIUM_V1 D5(令⑧):双倍率组(价格组之后、档位之前)
    'virtualModels.fieldSaleMultiplier',
    'virtualModels.fieldPurchaseMultiplier',
    'virtualModels.fieldTier',
    'virtualModels.fieldActive',
    // YTTERBIUM_V1 D5(业主令⑤):同步锁挂「状态」组末尾(与实体同表单,STACK_V1 FM-08)
    'virtualModels.fieldPriceSyncLocked',
    // WO-164 令⑤:元数据同步锁与价格同步锁同组殿后
    'virtualModels.fieldMetadataSyncLocked',
  ],
}

/** 菜单条目序约定:查看 → 复制 → 编辑 → 删除(destructive 殿后)。 */
export const MENU_ITEM_ORDER = ['view', 'copy', 'edit', 'delete'] as const

/**
 * 判定字段序列是否为目标表单域序的子序列(纯函数,供 `formFields.spec` 与 e2e 共用)。
 * 比较依据 = **首现位置**(同键多次出现合法:弹层/子表行复用同一字段标签)。
 * 返回首个违例描述;合法返回 null。
 */
export function firstFormFieldViolation(domain: FormDomain, keys: readonly string[]): string | null {
  const order = FORM_FIELD_ORDER[domain]
  const seen = new Set<string>()
  let prev = -1
  let prevKey: string | null = null
  for (const key of keys) {
    const at = order.indexOf(key)
    if (at < 0) return `unregistered-field:${key}`
    // 同键已出现过 ⇒ 复用(弹层/子表行),不重复判定
    if (seen.has(key)) continue
    seen.add(key)
    if (at < prev) return `out-of-order:${prevKey}->${key}`
    prev = at
    prevKey = key
  }
  return null
}
