import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * PALLADIUM_V1 D3(业主要求③:「框里有复制/测速/显隐钮 ⇒ 中间的分割线也高亮,很丑」)
 * 的**载体位置**判据(不变量 V85:在用环单载体)。
 *
 * 为什么这条只能这样判:jsdom **不加载本站样式表**,`getComputedStyle` 在这里读不到级联结果,
 * 所以「内层到底有没有被上漆」在单测面结构上不可见 —— 真机测量由 `e2e/f04-focus-ring.spec.ts`
 * 负责(量计算值 = 墨迹判据)。本件守的是**另一半**:规则是否只让容器持环、有没有长出第二份
 * 上漆位。两半合起来才是这条要求的完整验收。
 *
 * 旧缺陷的形状(已在本仓造成业主可见症状):同一枚 `:where()` 里既列内层
 * `[data-slot='input']:focus` 又列容器 `[data-slot='input-group']:has(…)`,
 * 于是聚焦一次、上漆两处;内层 3px 光圈外扩到与 addon 的接缝上,被读成「分割线亮了」
 * (格内并不存在任何分割线 class:`divide-x`/`border-s` 于 `ui/` 之外全仓零命中)。
 */
const CSS_SRC = readFileSync(
  join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'assets', 'index.css'),
  'utf-8',
)

/** 取 `@layer <name> { … }` 块体(花括号配对);块不存在返回空串。 */
function layerBlock(name: string): string {
  const head = `@layer ${name} {`
  const at = CSS_SRC.indexOf(head)
  if (at < 0) return ''
  const open = CSS_SRC.indexOf('{', at)
  let depth = 0
  for (let i = open; i < CSS_SRC.length; i++) {
    if (CSS_SRC[i] === '{') depth += 1
    else if (CSS_SRC[i] === '}') {
      depth -= 1
      if (depth === 0) return CSS_SRC.slice(open, i + 1)
    }
  }
  throw new Error('@layer 块花括号不配对')
}

/** 律动块本体(从 `:where(` 到其闭合的 `)` 选择器串),用于逐臂对账。 */
function ringBlock(): string {
  const at = CSS_SRC.indexOf(':where(\n    /* 单载体律')
  expect(at, 'V51/V85 律动块锚点缺失(整块被改写或搬走)').toBeGreaterThanOrEqual(0)
  let depth = 0
  for (let i = CSS_SRC.indexOf(':where(', at); i < CSS_SRC.length; i++) {
    const c = CSS_SRC[i]
    if (c === '(') depth += 1
    else if (c === ')') {
      depth -= 1
      if (depth === 0) return CSS_SRC.slice(at, i + 1)
    }
  }
  throw new Error('律动块括号不配对')
}

describe('在用环单载体 (PALLADIUM D3 / V85)', () => {
  it('扫描面自证:原文采集非空且律动块有足量臂位', () => {
    expect(CSS_SRC.length, 'index.css 原文必须读到(0 = 本件空转)').toBeGreaterThan(4000)
    const arms = ringBlock().split(',\n').filter(s => s.includes('[data-slot='))
    // 命中下限自证:臂数掉到 5 以下说明块被裁空,「零违规」就只是「什么都没扫到」
    expect(arms.length, `律动臂位过少:${arms.length}`).toBeGreaterThanOrEqual(9)
  })

  it('组内 input/textarea 一律摘漆:容器是唯一载体', () => {
    const block = ringBlock()
    expect(block).toContain(":not([data-slot='input-group'] [data-slot='input'])")
    expect(block).toContain(":not([data-slot='input-group'] [data-slot='textarea'])")
    // 反向不变:裸臂(无 :not 排除)= 二次上漆回潮,必须不可达
    expect(block, '内层裸臂回潮 ⇒ 组内元素自画一圈 ⇒ 业主点名的分割线形态')
      .not.toMatch(/\[data-slot='input'\]:focus,/)
    expect(block).not.toMatch(/\[data-slot='textarea'\]:focus,/)
    // 容器臂必须在位(摘掉内层不等于取消在用反馈)
    expect(block).toContain("[data-slot='input-group']:has(:is(input, textarea):focus)")
  })

  it('OTP 只点亮活动格(六格相邻边框就是字面分割线)', () => {
    const block = ringBlock()
    expect(block).toContain("[data-slot='input-otp-slot'][data-active='true']")
    expect(block, '全格上环回潮 ⇒ 验证码框整排亮边')
      .not.toMatch(/\[data-slot='input-otp'\]:focus-within \[data-slot='input-otp-slot'\],/)
  })

  it('内层默认轮廓与阴影轨一并摘除,且规则留在分层之外', () => {
    expect(CSS_SRC, '组内元素仍留默认 outline 或 ring 阴影轨 ⇒ 接缝处读出一条亮线(容器才是唯一载体)')
      .toMatch(/\[data-slot='input-group'\] :is\(input, textarea\) \{\s*outline: none;\s*box-shadow: none;?\s*\}/)
    const base = layerBlock('base')
    expect(base.length, 'base 层块未采到 = 配对逻辑失效').toBeGreaterThan(100)
    expect(base, '律动块落进 @layer base ⇒ 被件自带 utilities 压掉(CAESIUM 第 8 条在册教训)')
      .not.toContain("[data-slot='input']:focus")
    expect(CSS_SRC, '无层纪律锚点词缺失').toContain('V51-UNLAYERED')
  })

  it('让位双闸在位:校验红边优先于「在用即品牌」', () => {
    // 无层规则优先级最高 ⇒ 不显式让位就会把错误态洗成品牌色(V:错误必须可见)
    expect(CSS_SRC).toContain(":not([aria-invalid='true'])")
    // 组合件容器的无效态走 data-invalid(上游用该属性,不是 aria-invalid)
    expect(CSS_SRC, '容器无效态未让位 ⇒ 红框被品牌环覆盖').toContain(":not([data-invalid='true'])")
  })
})
