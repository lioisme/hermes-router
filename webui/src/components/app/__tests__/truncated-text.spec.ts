import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { type VueWrapper } from '@vue/test-utils'
import { type Component, h, nextTick, ref } from 'vue'
import TruncatedText from '@/components/app/TruncatedText.vue'
import { mountInHost } from '@/tests/host'
import { TOOLTIP_DELAY_MS, TRUNCATION_MEASURE_QUIET_MS } from '@/lib/float'

/**
 * STACK_V1 W6(R-29 测试面缺口收口):「真截断才挂提示」的**判据本体**。
 *
 * 登记表原文是「现无独立用例 ⇒ 如实登记为缺口,W5 补一件最小 spec(挂载/不挂载两支)」。
 * W5 收官时没补,本批补上 —— 这条判据的两支各有一种必然失败形态,而旧覆盖都抓不到:
 *
 * - 「未截断却挂提示」= 恒挂 Tooltip 的形态(业主点名过的重复全文噪声)。`metrics.spec` 的
 *   落档扫描只看 class 与列档,**看不到运行时到底挂没挂**;
 * - 「该挂却没挂」= 测量条件写错(旧形态只测横向 `scrollWidth`,多行 `lines` 档漏纵向)。
 *   e2e `m01` 量的是真视口像素,那枚 `+1` 容差与 `lines` 分支的逻辑边界都不在其扫描面内。
 *
 * jsdom 无布局 ⇒ `scrollWidth/clientWidth` 恒 0,两支会退化成「永远判为未截断」而让
 * 「该挂」一支**不可能红**。故本文件接管这两个测量面(prototype getter),把宽度差做成
 * 可控输入;观察器单例律不在此重复(`RH-08c/d` 已在册,而 jsdom 里 reka 自己也建观察器,
 * 计数判据会把它的实例一起算进来 = 假红)。
 */

let scrollWidthOf = 0
let clientWidthOf = 0
let scrollHeightOf = 0
let clientHeightOf = 0

beforeAll(() => {
  const box = (name: string, read: () => number) =>
    Object.defineProperty(Element.prototype, name, { configurable: true, get: read })
  box('scrollWidth', () => scrollWidthOf)
  box('clientWidth', () => clientWidthOf)
  box('scrollHeight', () => scrollHeightOf)
  box('clientHeight', () => clientHeightOf)
})

const FULL_TEXT = 'https://api.example-provider-01.internal/v1/chat/completions'

let wrapper: VueWrapper | null = null

/** 溢出量与 `measure()` 的 `+1` 容差同尺:横向/纵向差值 ≤1 都判为未截断 */
function overflowBy(px: number): void {
  clientWidthOf = 120
  scrollWidthOf = 120 + px
  clientHeightOf = 20
  scrollHeightOf = 20 + px
}

function mountTruncated(props: Record<string, unknown> = {}) {
  wrapper = mountInHost(TruncatedText, { props: { text: FULL_TEXT, ...props } })
  return wrapper
}

/**
 * 换文体:被测件的文字由这枚 ref 承载。
 * 走它而不是 `setProps` —— `mountInHost` 的宿主把 props 对象闭包住了,对它 setProps
 * 会在下一次重渲染时被原对象覆盖 ⇒ 「换文」根本没发生,这一支就成了假绿。
 */
const textRef = ref(FULL_TEXT)
const TextCarrier: Component = {
  render: () => h(TruncatedText, { text: textRef.value }),
}

function content(): Element | null {
  return document.body.querySelector('[data-slot="tooltip-content"]')
}

/**
 * 悬停开出。`nextTick` 那一拍是必需的:`measure()` 在 `onMounted` 里翻转 `truncated`,
 * 而 `:disabled="!truncated"` 要到父组件重渲染后才落到 reka 的 `TooltipRoot` ——
 * 少这一拍就等于在「提示还被禁用」的那一刻派发事件,真截断一支会假红。
 */
async function openByHover(): Promise<void> {
  await nextTick()
  const trigger = wrapper!.find('span')
  expect(trigger.exists(), '文本节点必须在场(它就是触发器)').toBe(true)
  await trigger.trigger('pointermove', { pointerType: 'mouse' })
  await vi.advanceTimersByTimeAsync(TOOLTIP_DELAY_MS + 10)
}

afterEach(() => {
  wrapper?.unmount()
  wrapper = null
  document.body.innerHTML = ''
  overflowBy(0)
  textRef.value = FULL_TEXT
})

describe('真截断才挂提示(R-29 判据本体)', () => {
  it('未截断 = 悬停不出提示(恒挂形态在此当场红)', async () => {
    vi.useFakeTimers()
    overflowBy(0)
    mountTruncated()
    await openByHover()
    expect(content(), '值完整可见时不得弹出重复全文').toBeNull()
    expect(wrapper!.text()).toContain(FULL_TEXT)
    vi.useRealTimers()
  })

  it('容差内的 1px 抖动不挂(measure 的 +1 是契约不是随手写)', async () => {
    vi.useFakeTimers()
    overflowBy(1)
    mountTruncated()
    await openByHover()
    expect(content(), '亚像素舍入不得被读成截断').toBeNull()
    vi.useRealTimers()
  })

  it('真截断 = 悬停出提示,正文是完整原文', async () => {
    vi.useFakeTimers()
    overflowBy(80)
    mountTruncated()
    await openByHover()
    const tip = content()
    expect(tip, '被裁掉时必须给出完整值').not.toBeNull()
    expect(tip?.textContent).toContain(FULL_TEXT)
    vi.useRealTimers()
  })

  it('lines 档走纵向测量(横向未溢出的多行截断也要能提示)', async () => {
    vi.useFakeTimers()
    overflowBy(0)
    scrollWidthOf = 200
    clientWidthOf = 200
    clientHeightOf = 40
    scrollHeightOf = 100
    mountTruncated({ lines: 2 })
    await openByHover()
    expect(content(), 'line-clamp 裁掉的行必须可提示').not.toBeNull()
    vi.useRealTimers()
  })

  it('文本换事后重测(换长值不重测 = 该格从此调不出提示)', async () => {
    vi.useFakeTimers()
    overflowBy(0)
    // 经**响应式宿主**换文:`mountInHost` 的宿主把 props 对象闭包住了,对它 setProps
    // 会在下一次重渲染时被原对象覆盖 ⇒ 换文根本没发生(测试假通过/假失败都可能)。
    textRef.value = FULL_TEXT
    wrapper = mountInHost(TextCarrier)
    await openByHover()
    expect(content(), '先按未截断挂载').toBeNull()
    overflowBy(120)
    textRef.value = `${FULL_TEXT}-and-much-longer`
    // 批处理形态(OSMIUM D1):换文只入队,决议要等过静默窗 —— 推进量取自同一枚常量,
    // 不得在此另抄一个毫秒数(那会变成「测试猜实现」的第二口径)
    await vi.advanceTimersByTimeAsync(TRUNCATION_MEASURE_QUIET_MS + 60)
    await openByHover()
    expect(content(), '换成长值后必须重新判为截断').not.toBeNull()
    vi.useRealTimers()
  })
})
