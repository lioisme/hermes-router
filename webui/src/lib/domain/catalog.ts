/**
 * 上游模型目录分组单源(ORION_V1 D4)。
 *
 * 发现模型对话框要求分组呈现(禁止平铺)、支持整组选择与搜索。上游目录
 * (`GET /admin/channels/{id}/models`)返回平铺模型 id 字符串,分组由客户端
 * 按族(family)启发式归并:
 * - 含 `/`(如 `Qwen/Qwen3-8B`)→ 取 `/` 前的命名空间;
 * - 否则取首个 `:`/`.`/`-` 之前的段(如 `glm-4.5-flash` → glm、
 *   `deepseek-chat` → deepseek、`llama3.1:8b` → llama3),并剥离尾随版本
 *   数字(`qwen3` → qwen);剥离后仅剩 1 字符(如 `o3`)则保留原段;
 * - 单例族并入 `OTHER`(其他)组,避免目录退化为全平铺;
 * - 组间按族名 NOCASE 序(OTHER 恒居末),组内按 NOCASE 序(R8 名称序口径)。
 */

import { classify, normalizeModelId } from './modelvendor'

/** 其他组哨兵键(单例族归并;展示层按 locale 渲染标题) */
export const CATALOG_OTHER_GROUP = '__other__'

export interface CatalogGroup {
  /** 族名(小写归一);`__other__` = 单例归并组 */
  key: string
  /** 展示名(族名原形;other 组由展示层本地化) */
  label: string
  items: string[]
}

/** 提取模型族名(小写归一;规则见模块注释) */
function familyOf(model: string): string {
  // PROMETHIUM_V1 D13(业主第五十五次令⑱「模型匹配模型厂商的功能要求仅实现一份…
  // 其他领域也同理」):命名空间段 = `modelvendor.normalizeModelId` 的归一化产物
  // (全站唯一「模型 id 归一化」事实源);本函数只在其上做族分组启发式
  // (归一化串已剥前缀/后缀 ⇒ 分组键更稳定),族语义(单例并入 OTHER)保持本域。
  //
  // **YTTERBIUM_V1 D4(业主令④,2026-10-14)**:族名改吃**识别引擎单源** ——
  // 旧形态在归一化串上再做一层「首个 `-`/`.`/`:` 前的段」启发式,等于给同一
  // 模型身份写了第二套切分规则(与 `classify` 的锚定判据可能分叉:`glm-4.5` 走
  // 启发式得 `glm`,而 `claude-sonnet-4-5` 会得 `claude` —— 恰好都对纯属巧合,
  // `gpt-4o-2024` 得 `gpt` 也对,但 `Qwen/Qwen2.5-72B` 这类已由归一化处理)。
  // 现:先问引擎要厂商键(`classify`),命中即用引擎口径作族名(全站同一判据);
  // 未命中(`other`/`unknown` = 目录外的自有/微调模型)才回落到本地的段切分。
  // ← 回落层是**分组兜底**,不是识别:它不产出厂商归属,只把「引擎不认识的串」
  //    归成组,禁止任何场景把它当厂商判据读。
  const norm = normalizeModelId(model.trim())
  const vendor = classify(norm)
  if (vendor !== 'other' && vendor !== 'unknown') return vendor
  if (norm.includes('/')) {
    const ns = norm.slice(0, norm.indexOf('/'))
    return ns || norm
  }
  const head = norm.split(/[:.]/, 1)[0] ?? norm
  const seg = head.split('-', 1)[0] ?? norm
  const stripped = seg.replace(/\d+$/, '')
  // 剥离版本数字后为空或仅剩 1 字符(如 o3 / b1)→ 保留原段
  const family = stripped.length >= 2 ? stripped : seg
  return family || norm
}

const nocase = (a: string, b: string) => {
  const al = a.toLowerCase()
  const bl = b.toLowerCase()
  return al === bl ? a.localeCompare(b) : al < bl ? -1 : 1
}

/** 平铺模型 id 列表 → 分组(输入零去重假设;空输入 → 空数组) */
export function groupCatalogModels(models: readonly string[]): CatalogGroup[] {
  const byFamily = new Map<string, { label: string; items: string[] }>()
  for (const model of models) {
    const trimmed = model.trim()
    if (!trimmed) continue
    const key = familyOf(trimmed)
    const entry = byFamily.get(key)
    if (entry) {
      entry.items.push(trimmed)
    }
    else {
      byFamily.set(key, { label: key, items: [trimmed] })
    }
  }
  const groups: CatalogGroup[] = []
  const other: CatalogGroup = { key: CATALOG_OTHER_GROUP, label: CATALOG_OTHER_GROUP, items: [] }
  for (const [key, { label, items }] of byFamily) {
    if (items.length === 1) {
      // 单例族归并进「其他」;用展开而非 items[0] —— 长度已判,展开既等价又不逼出类型洞
      other.items.push(...items)
    }
    else {
      groups.push({ key, label, items: items.sort(nocase) })
    }
  }
  groups.sort((a, b) => nocase(a.key, b.key))
  if (other.items.length > 0) {
    other.items.sort(nocase)
    groups.push(other)
  }
  return groups
}
