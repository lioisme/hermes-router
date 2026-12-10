import { describe, expect, it } from 'vitest'
import { groupCatalogModels } from '../catalog'

/**
 * ORION_V1 D4:目录分组单源 —— 族启发式/单例归并/排序口径。
 *
 * **YTTERBIUM_V1 D4(业主令④,2026-10-14)改判**:族名先吃**识别引擎单源**
 * (`modelvendor::classify` 的 TS 镜像)。旧形态在归一化串上自写「首段切分」
 * 启发式 = 同一模型身份两套切分规则(与 `classify` 锚定判据可能分叉)。现:
 * 引擎命中 ⇒ 族名 = 厂商键(全站同一判据);仅 `other`/`unknown`(目录外自有/
 * 微调模型)回落到本地段切分作**分组兜底**(不产出厂商归属)。
 */
describe('groupCatalogModels', () => {
  it('厂商命中时族名 = 识别引擎键(命名空间不再自成一套切分)', () => {
    const groups = groupCatalogModels([
      'Qwen/Qwen3-8B',
      'Qwen/Qwen3-32B',
      'glm-4.5-flash',
      'glm-4.5-air',
      'deepseek-chat',
    ])
    const keys = groups.map(g => g.key)
    // glm 系归 **chatglm**(lobe 模型方键;厂商口径,不是名字首段);
    // deepseek 仅单例 → 归并「其他」且恒居末(单例归并规则不变)。
    // ↓ 旧形态把 glm/llama 各按首段自开一族,与引擎口径分叉(本次改判的靶心)。
    // 族序 = 键名 NOCASE 序(全站名称序同口径;`chatglm` 现排在 `qwen` 前)
    expect(keys).toEqual(['chatglm', 'qwen', '__other__'])
    expect(groups[0]!.items).toEqual(['glm-4.5-air', 'glm-4.5-flash'])
    expect(groups[1]!.items).toEqual(['Qwen/Qwen3-32B', 'Qwen/Qwen3-8B'])
    expect(groups[2]!.items).toEqual(['deepseek-chat'])
  })

  it('o3-mini 归 openai 族(旧形态误作 o 单例并入「其他」)', () => {
    const groups = groupCatalogModels(['o3-mini', 'gpt-4o', 'gpt-4o-mini', 'llama3.1:8b'])
    const keys = groups.map(g => g.key)
    // 引擎判 openai(o3/gpt 三成员)/ meta(llama 单例)⇒ llama 走单例归并进「其他」
    expect(keys).toEqual(['openai', '__other__'])
    expect(groups[0]!.items).toEqual(['gpt-4o', 'gpt-4o-mini', 'o3-mini'])
    expect(groups[1]!.items).toEqual(['llama3.1:8b'])
    // 单字符族 o 不再出现(旧启发式把 o3-mini 剥成 o)
    expect(keys).not.toContain('o')
  })

  it('llama 家族内多成员合组(meta 族;旧形态按 llama 段单开一族)', () => {
    const groups = groupCatalogModels(['llama3.1:8b', 'Llama-3.1-70B', 'llama-3.2-3b'])
    expect(groups.map(g => g.key)).toEqual(['meta'])
    // NOCASE 序(`Llama` 大写在前,与全站名称序同口径)
    expect(groups[0]!.items).toEqual(['Llama-3.1-70B', 'llama-3.2-3b', 'llama3.1:8b'])
  })

  it('引擎未命中(自有微调模型)回落段切分:同段仍可成组', () => {
    const groups = groupCatalogModels(['mycorp-alpha', 'mycorp-beta'])
    expect(groups.map(g => g.key)).toEqual(['mycorp'])
    expect(groups[0]!.items).toEqual(['mycorp-alpha', 'mycorp-beta'])
  })

  it('keeps short digit-suffixed families intact and sorts case-insensitively', () => {
    const groups = groupCatalogModels(['B1-Base', 'b1-Fast'])
    expect(groups.map(g => g.key)).toEqual(['b1'])
    expect(groups[0]!.items).toEqual(['B1-Base', 'b1-Fast'])
  })

  it('returns empty array for empty catalog and trims blanks', () => {
    expect(groupCatalogModels([])).toEqual([])
    expect(groupCatalogModels(['  ', ''])).toEqual([])
  })
})
