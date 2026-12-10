import { mountInHost } from '@/tests/host'
import { describe, expect, it } from 'vitest'
import PriceCell from '@/components/app/PriceCell.vue'
import PricingModeBadge from '@/components/app/PricingModeBadge.vue'
import { t } from '@/locales'

/**
 * AMERICIUM_V1 D4(第九十二次业主令④):计价模式与价格**两个指标**。
 * CURIUM_V1 D3(第九十三次业主令②):per_token 改判**账单 Token 同款两行制**。
 * BERKELIUM_V1 D6(第九十四次业主令⑤):价格**禁文字标注**,与模型调用记录 Token
 * 指标同套图标 —— 输入 `ArrowDown` / 输出 `ArrowUp` / 缓存 `DatabaseZap` /
 * 缓存写 `DatabaseBackup`;全称由 sr-only 承载(可访问名不删),浮层保留 KvRow 全称。
 *  - PriceCell 只渲染价格,模式徽标已拆到独立列(PricingModeBadge);
 *  - per_token 两行恒显:行 1 = 输入 + 输出,行 2 = 缓存(+ 缓存写);
 *  - per_request 单值;free 显「免费」;
 *  - 缓存写价未配置(0)或与命中价同值时不造第二档噪声。
 *  - 图标形态下 `data-testid` 锚在图标上(MetricTwoLine 契约),数值按行文本断言。
 */
type PriceCellProps = {
  input: number
  output: number
  cache: number
  cacheWrite?: number
  baseInput?: number | null
  baseOutput?: number | null
  baseCache?: number | null
  baseCacheWrite?: number | null
  basePerRequest?: number | null
  mode?: 'per_token' | 'per_request'
  perRequest?: number
  tier?: 'normal' | 'test' | 'free'
}
function mountCell(props: PriceCellProps) {
  return mountInHost(PriceCell, { props })
}

describe('PriceCell 双行两行制 (CURIUM D3 令②;BERKELIUM D6 图标化)', () => {
  it('per_token:行 1 = 输入↓ + 输出↑,行 2 = 缓存;文字标签退场,全称走 sr-only', () => {
    const w = mountCell({ input: 1.5, output: 3, cache: 0.2, mode: 'per_token', tier: 'normal' })
    expect(w.find('[data-testid="price-cell-mode"]').exists()).toBe(false)
    // 图标锚在位且 a11y 隐藏(可访问名由 sr-only 承载)
    const inputIcon = w.get('[data-testid="price-cell-input"]')
    const outputIcon = w.get('[data-testid="price-cell-output"]')
    const cacheIcon = w.get('[data-testid="price-cell-cache"]')
    for (const icon of [inputIcon, outputIcon, cacheIcon]) {
      expect(icon.attributes('aria-hidden')).toBe('true')
    }
    // 写价未配置(0)⇒ 不渲染第二档
    expect(w.find('[data-testid="price-cell-cache-write"]').exists()).toBe(false)
    // 两行骨架:输入/输出同行(主行),缓存独占次行;行盒与账单 Token 指标同锁
    const row1 = inputIcon.element.parentElement as HTMLElement
    const row2 = cacheIcon.element.parentElement as HTMLElement
    expect(row1).not.toBe(row2)
    expect(outputIcon.element.parentElement).toBe(row1)
    expect(row1.className).toContain('h-5')
    expect(row2.className).toContain('h-4')
    // 数值直出 + 全称在 sr-only(信息零损失)
    expect(row1.textContent).toContain('$1.50')
    expect(row1.textContent).toContain('$3.00')
    expect(row2.textContent).toContain('$0.20')
    expect(row1.querySelector('.sr-only')?.textContent).toBe(t('virtualModels.columnInputPrice'))
    expect(row2.querySelector('.sr-only')?.textContent).toBe(t('virtualModels.columnCachePrice'))
    // 视觉文字标签退场(同层不得出现 text-2xs 标签 span)
    expect(row1.querySelector('.text-2xs')).toBeNull()
    expect(row2.querySelector('.text-2xs')).toBeNull()
  })

  it('缓存写价独立配置且异于命中价 ⇒ 常显于次行(图标锚)', () => {
    const w = mountCell({ input: 1.5, output: 3, cache: 0.2, cacheWrite: 0.8, mode: 'per_token' })
    const cacheIcon = w.get('[data-testid="price-cell-cache"]')
    const writeIcon = w.get('[data-testid="price-cell-cache-write"]')
    const row2 = cacheIcon.element.parentElement as HTMLElement
    expect(writeIcon.element.parentElement).toBe(row2)
    expect(row2.textContent).toContain('$0.80')
    expect(row2.querySelectorAll('.sr-only')[1]?.textContent).toBe(t('virtualModels.columnCacheWritePrice'))
  })

  it('per_request:主显按次单价;三价不在格内', () => {
    const w = mountCell({ input: 1.5, output: 3, cache: 0.2, mode: 'per_request', perRequest: 0.02 })
    expect(w.find('[data-testid="price-cell-mode"]').exists()).toBe(false)
    expect(w.find('[data-testid="price-cell-per-request"]').text()).toBe('$0.02')
    expect(w.find('[data-testid="price-cell-input"]').exists()).toBe(false)
  })

  it('free 档:价格照常显示(类型只决定 payer;LAWRENCIUM D6 令⑩)', () => {
    const w = mountCell({ input: 1.5, output: 2, cache: 0.5, mode: 'per_token', tier: 'free' })
    expect(w.find('[data-testid="price-cell-input"]').exists()).toBe(true)
    expect(w.find('[data-testid="price-cell-free"]').exists()).toBe(false)
  })
})

describe('PricingModeBadge 独立指标 (AMERICIUM D4 令④)', () => {
  it('per_token / per_request 短标', () => {
    const token = mountInHost(PricingModeBadge, { props: { mode: 'per_token' } })
    expect(token.get('[data-testid="pricing-mode-badge"]').text()).toBe(t('virtualModels.pricingModeShortPerToken'))
    token.unmount()
    const req = mountInHost(PricingModeBadge, { props: { mode: 'per_request' } })
    expect(req.get('[data-testid="pricing-mode-badge"]').text()).toBe(t('virtualModels.pricingModeShortPerRequest'))
    req.unmount()
  })

  // DUBNIUM_V1 D3(令⑬)改判:计价模式恒按 pricing_mode,「免费」唯类型列 ——
  // 旧「free 档显免费」断言随 isFree 分支一并退役。
  it('free 档仍显 per_token 短标(模式 ≠ 类型)', () => {
    const w = mountInHost(PricingModeBadge, { props: { mode: 'per_token' } })
    expect(w.get('[data-testid="pricing-mode-badge"]').text()).toBe(t('virtualModels.pricingModeShortPerToken'))
    w.unmount()
  })
})
