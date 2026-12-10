import { describe, expect, it } from 'vitest'
import { normalizeModelId } from '@/lib/domain/modelvendor'
import golden from './fixtures/model-id-golden.json'

/**
 * MENDELEVIUM_V1 D6(MD-34):模型 id 归一化**黄金语料**对账。
 *
 * 夹具 = `./fixtures/model-id-golden.json`(与 Rust
 * `shared::modelvendor::normalize_model_id` 的测试**共读同一份文件**)——
 * 任一侧算法漂移 ⇒ 本件或 Rust 同名测试即红;禁两侧各写一份用例表
 * (PROMETHIUM_V1 D13 镜像合法化的漂移防线)。
 */
describe('model id 归一化黄金语料(⇄ Rust shared::modelvendor)', () => {
  it('normalizeModelId 逐例等于夹具期望值', () => {
    expect(golden.cases.length).toBeGreaterThanOrEqual(10)
    for (const c of golden.cases) {
      expect(normalizeModelId(c.in), JSON.stringify(c.in)).toBe(c.out)
    }
  })
})
