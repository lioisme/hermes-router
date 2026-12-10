/**
 * 上游模型展示命名空间(RECTIFY_V3 D5 / PORTAL_V2 §5.2.1):
 * 全局唯一可读形态 = `{提供商 ID}/{上游模型 ID}`(词表按 `docs/TERMS.md` §2)。
 *
 * - 上游模型 ID(`vendor_model_id`)是 wire 锚 = 实体唯一身份(RECTIFY_V1 D4:
 *   发往上游的 model 串,创建后不可变);「显示名」概念已随 PINNACLE_V1 D4 物理退役,
 *   本模块不再有 name 分支(旧注释描述该列属漂移,HORIZON_V1 D4/NM-45 更正);
 * - RUTHENIUM_V1 D3/V91:归属缺失(slug 空)= 退化为**裸 wire 锚** —— 内部自增
 *   编号(`#<n>`,TERMS.md §2)不再出现在任何展示位;slug 由服务端富化随行自带
 *   (`channel_slug`),旧「`#channel_id` 前缀回落」随富化失活,判据禁回潮。
 */
export interface QualifiedSource {
  vendor_model_id: string
  channel_slug?: string | null
}

export function qualifiedName(m: QualifiedSource): string {
  const ns = m.channel_slug?.trim() ?? ''
  return ns ? `${ns}/${m.vendor_model_id}` : m.vendor_model_id
}
