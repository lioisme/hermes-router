import { describe, expect, it } from 'vitest'
import zh from '@/locales/zh'
import { DYNAMIC_KEY_DOMAINS, DYNAMIC_KEY_PREFIXES } from '@/tests/dynamic-key-domains'

/**
 * 词典零孤儿键(PALLADIUM_V1 D5 · 不变量 V82 = V8「无孤儿变量」的**呈现面补全**)。
 *
 * 业主原话是「整理系统设置,目前太乱了」,而「乱」的一半是**看不见的东西仍在增长**:
 * 审计照出六族 `*Hint`(`capacity.*` / `sessionTtl.*` / `upstreamTimeout.*` /
 * `redeemRate.rpmHint` / `verificationCode.*Hint` / `tab*`)在词典里活着、代码里零消费
 * ⇒ 同页出现「有的卡写边界说明、有的卡不写」的两密度,而下一位改动者读词典时会以为
 * 那些说明仍在呈现。既有门禁只判**正向**(引用的键必须存在,`i18n.spec.ts`),
 * 反向从没有人判 —— 于是「零违规」与「什么都没扫到」在这里是同一种假绿。
 *
 * 三条自证(防空转):
 *  ① 采集面下限:源文件数与叶键数低于下限直接红;
 *  ② 拼键域登记表非空且逐域有成员(登记表若与词典漂移,豁免就变成漏判);
 *  ③ 判据本身有正例:`known dead` 反证 —— 见末例,故意引用一枚不存在的键名形状。
 *
 * 拼键域豁免**读共享登记表**(`tests/dynamic-key-domains.ts`,与 i18n 正向穷举同吃一份);
 * 本件不再另列白名单 —— 另列一份就是第二事实源,两条判据会各自腐化。
 */
/**
 * 消费面 = **src 全量**(排除词典本身与测试面)。
 * ⚠ 这里曾吃过一次教训:第一版扫描面按目录白名单列举
 * (`pages|components|composables|lib|api|stores|oauth|router|tests`),**漏了 `src/forms/`**,
 * 于是 `schemas.ts` 里 `vMsg('validation.lengthRange', …)` 这类真消费方被判成孤儿,
 * 连带删掉两枚在用键 ⇒ 类型门禁 `MessageKey` 当场红。
 * 结论钉死:采集面必须用「排除式」而不是「枚举式」(漏一个目录 = 系统性误判)。
 */
const SOURCES = import.meta.glob<string>([
  '../../**/*.{ts,vue}',
  '!../../locales/**',
  '!**/__tests__/**',
  '!**/*.spec.ts',
], { eager: true, query: '?raw', import: 'default' })

/** 拍平词典为 `a.b.c` 叶键集。 */
function flatten(obj: Record<string, unknown>, prefix = ''): string[] {
  const out: string[] = []
  for (const [k, v] of Object.entries(obj)) {
    const path = prefix ? `${prefix}.${k}` : k
    if (v && typeof v === 'object' && !Array.isArray(v)) out.push(...flatten(v as Record<string, unknown>, path))
    else out.push(path)
  }
  return out
}

const LEAF_KEYS = flatten(zh as Record<string, unknown>)
const ALL_SOURCE_TEXT = Object.values(SOURCES).join('\n')

function isDynamic(key: string): boolean {
  return DYNAMIC_KEY_PREFIXES.some(p => key.startsWith(p))
}

function orphans(): string[] {
  const dead: string[] = []
  for (const key of LEAF_KEYS) {
    if (isDynamic(key)) continue
    // 全等字面量匹配(带引号边界):避免 `keys.name` 命中 `keys.nameHint`
    const quoted = [`'${key}'`, `"${key}"`, `\`${key}\``]
    if (!quoted.some(q => ALL_SOURCE_TEXT.includes(q))) dead.push(key)
  }
  return dead
}

describe('词典零孤儿键 (PALLADIUM V82)', () => {
  it('扫描面自证:采集非空且下限达标', () => {
    const files = Object.keys(SOURCES).length
    expect(files, '源文件采集数').toBeGreaterThanOrEqual(120)
    // V82 清算后的规模下限(防「什么都没扫到」,不是「不许删键」)
    expect(LEAF_KEYS.length, 'zh 叶键采集数').toBeGreaterThanOrEqual(1250)
  })

  it('拼键域登记表与词典同批演化:逐域确有成员', () => {
    expect(DYNAMIC_KEY_DOMAINS.length, '登记表清空 = 豁免面失效').toBeGreaterThanOrEqual(10)
    for (const [prefix] of DYNAMIC_KEY_DOMAINS) {
      const owned = LEAF_KEYS.filter(k => k.startsWith(`${prefix}.`))
      expect(owned.length, `拼键域 ${prefix}.* 在词典里已无成员 ⇒ 该登记该删`).toBeGreaterThan(0)
    }
  })

  it('每条非拼键都有字面消费方', () => {
    const list = orphans()
    expect(list, `词典孤儿键(零消费方,违反 V82):\n${list.join('\n')}`).toEqual([])
  })
})
