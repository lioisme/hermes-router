import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { h } from 'vue'
import AppTooltip from '@/components/app/AppTooltip.vue'
import { mountInHost } from '@/tests/host'
import { TOOLTIP_DELAY_MS, TOOLTIP_TOUCH_AUTO_CLOSE_MS } from '@/lib/float'

/**
 * STACK_V1 QG-03:浮层**开合**在组件面可观察(旧形态全仓做不到)。
 *
 * `tests/setup.ts` 以前把浮层四件套整体打桩成「插槽直传 + 手写 Teleport」——内容恒在 DOM,
 * 于是「悬停/轻点到底开不开得出来」这一整类缺陷(宿主缺失、延迟时序错、禁用态仍派发、
 * 触发器不是叶子)在单测层**结构上不可见**,只能等 e2e。本文件就是那枚反证:
 * 真 Provider(同 `lib/float.ts` 常量)+ 真 reka 件,内容只在打开后存在。
 *
 * **负控在册**(本地负控脚本):
 * 把 `tests/host.ts` 的那层浮层宿主摘掉 ⇒ 本文件因 reka 的「必须在宿主件之内使用」注入
 * 错误全红;把 `tests/setup.ts` 的旧桩
 * 植回 ⇒ 「未触发时不得有内容」一支当场红(桩恒渲染)。两种退化形态都会被本用例抓到,
 * 所以这条判据不是空转臂。
 *
 * reka 的桌面开合腿 = `pointermove` → `onTriggerChange` + provider 的 `delayDuration`
 * 计时(源码 `TooltipTrigger.js` 的 `tooltipListeners`,**不是** `mouseenter`),
 * 触屏腿 = `pointerType === 'touch'` 直接 return ⇒ 由 `AppTooltip` 自管(归 e2e `t01`)。
 */

let wrapper: VueWrapper | null = null

function mountTip(props: Record<string, unknown> = {}) {
  wrapper = mountInHost(AppTooltip, {
    props: { label: '提示正文', ...props },
    // `as-child` 要求恰一枚**元素**子级 ⇒ 槽只能给渲染函数(字符串槽需要运行时
    // 模板编译器,vitest 面不带它,旧写法会静默渲成文本)。
    slots: { default: () => h('span', { id: 'tip-trigger' }, '值') },
  })
  return wrapper
}

function content(): Element | null {
  return document.body.querySelector('[data-slot="tooltip-content"]')
}

async function openByHover(): Promise<void> {
  const trigger = wrapper!.find('#tip-trigger')
  expect(trigger.exists(), '触发元素必须在场').toBe(true)
  await trigger.trigger('pointermove', { pointerType: 'mouse' })
  await vi.advanceTimersByTimeAsync(TOOLTIP_DELAY_MS + 10)
}

afterEach(() => {
  wrapper?.unmount()
  wrapper = null
  // 浮层挂在 body 上,卸载后必须清干净,否则下一支读到上一支的残影
  document.body.innerHTML = ''
})

describe('浮层开合(QG-03:真件下才可观察)', () => {
  it('未触发 = 内容不存在(旧桩形态在此处恒真 ⇒ 该支即负控)', async () => {
    vi.useFakeTimers()
    mountTip()
    await vi.advanceTimersByTimeAsync(1000)
    expect(content(), '未悬停不得有浮层').toBeNull()
    expect(wrapper!.text()).toContain('值')
    vi.useRealTimers()
  })

  it('悬停过延迟 = 内容出现且带正文', async () => {
    vi.useFakeTimers()
    mountTip()
    await openByHover()
    const tip = content()
    expect(tip, 'pointermove 后应浮现').not.toBeNull()
    expect(tip?.textContent).toContain('提示正文')
    vi.useRealTimers()
  })

  it('浮层外按下 = 内容收起(不留下幽灵节点)', async () => {
    vi.useFakeTimers()
    mountTip()
    await openByHover()
    expect(content()).not.toBeNull()
    // 关的那条腿**不是**「指针离开触发器」:reka 缺省是 hoverable content
    // (`TooltipRoot.js::onTriggerLeave` 在未开 `disableHoverableContent` 时只 clearTimer,
    // 而本站宿主 App.vue 没关它 —— 指针可以从触发器走进浮层里读长提示)。
    // 真能关掉的是「浮层外按下」(`DismissableLayer` → `onDismiss` → `rootContext.onClose`)
    // 与离开浮层本体 ⇒ 这里断前者。
    document.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))
    await vi.advanceTimersByTimeAsync(1000)
    expect(content(), '浮层外按下后必须关闭').toBeNull()
    vi.useRealTimers()
  })

  it('disabled = 悬停也不开(TruncatedText 未真截断时的静默态)', async () => {
    vi.useFakeTimers()
    mountTip({ disabled: true })
    await openByHover()
    expect(content(), '禁用态不得浮现提示').toBeNull()
    vi.useRealTimers()
  })

  it('缺 Provider 必炸:宿主不是可选件(单测面不得退回打桩)', async () => {
    // 裸挂载 = 没有 App.vue / mountInHost 那一层浮层宿主 ⇒ reka 直接抛注入错误
    // ("Component must be used within …")。这支钉的是「宿主是结构必需」这一事实本身:
    // 哪天有人想再用桩糊过去,这里先红。
    expect(() => mount(AppTooltip, { props: { label: 'x' } })).toThrowError(
      /must be used within/,
    )
  })
})

/**
 * 触屏档自管开合(`AppTooltip` 的四条状态律)。
 *
 * 这支**过去做不到**:`lib/float.ts::hasActionableTrigger` 之所以是纯函数而不是组件内断言,
 * 理由就写在 `tooltip-anchor.spec.ts:7-9` —— 「setup 把浮层四件套 mock 成插槽直传件(恒渲染
 * 内容),组件面无从观察开合」。QG-03 拆掉那层桩之后,本站自己的触屏状态机(轻点开 / 点外关 /
 * Esc 关 / 2.5s 自关)第一次在单测层可断,不必再全靠 e2e `t01`(那一层仍跑真机行为,不重复判)。
 */
describe('触屏档开合(coarse 指针,AppTooltip 自管)', () => {
  /** 把 `(pointer: coarse)` 打成 true —— setup 的全局 polyfill 恒 false(桌面语义) */
  function asCoarse(): void {
    vi.stubGlobal('matchMedia', (query: string): MediaQueryList => ({
      matches: query === '(pointer: coarse)',
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }) as unknown as MediaQueryList)
  }

  afterEach(() => vi.unstubAllGlobals())

  it('轻点静态值 = 开出;点外 = 关', async () => {
    vi.useFakeTimers()
    asCoarse()
    mountTip()
    const trigger = wrapper!.find('#tip-trigger')
    await trigger.trigger('click')
    await vi.advanceTimersByTimeAsync(50)
    expect(content(), '轻点后必须浮现提示(触屏无 hover)').not.toBeNull()
    // 点外:document 捕获阶段的 pointerdown(AppTooltip 自己挂的监听)
    document.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))
    await vi.advanceTimersByTimeAsync(50)
    expect(content(), '点外必须关闭').toBeNull()
    vi.useRealTimers()
  })

  it('Esc = 关(键盘可达退出路径)', async () => {
    vi.useFakeTimers()
    asCoarse()
    mountTip()
    await wrapper!.find('#tip-trigger').trigger('click')
    await vi.advanceTimersByTimeAsync(50)
    expect(content()).not.toBeNull()
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await vi.advanceTimersByTimeAsync(50)
    expect(content(), 'Esc 后必须关闭').toBeNull()
    vi.useRealTimers()
  })

  it('到时自关(TOOLTIP_TOUCH_AUTO_CLOSE_MS,不留常驻浮层)', async () => {
    vi.useFakeTimers()
    asCoarse()
    mountTip()
    await wrapper!.find('#tip-trigger').trigger('click')
    await vi.advanceTimersByTimeAsync(50)
    expect(content()).not.toBeNull()
    await vi.advanceTimersByTimeAsync(TOOLTIP_TOUCH_AUTO_CLOSE_MS + 50)
    expect(content(), '超时必须自关').toBeNull()
    vi.useRealTimers()
  })

  it('禁用件也可开出提示(「为何不可点」正是最需要解释的时刻)', async () => {
    vi.useFakeTimers()
    asCoarse()
    wrapper = mountInHost(AppTooltip, {
      props: { label: '先选提供商才能添加' },
      slots: { default: () => h('button', { id: 'tip-trigger', disabled: true }, '添加') },
    })
    // 宿主未 attachTo ⇒ SUT 不在 document.body 里,只能经 wrapper 取元素
    // (浮层本身经 Portal 挂 body,故 `content()` 用 document 查询是对的)。
    // 这里刻意**不用** `wrapper.trigger()`:VT 对 `disabled` 元素直接跳过派发,
    // 而本支断的正是「禁用件也要能开出解释」—— 真实触屏轻点由 OS 派发到元素,
    // 浏览器只是不把它当激活,故手派发才是对的等价形态。
    wrapper!.find('#tip-trigger').element.dispatchEvent(
      new MouseEvent('click', { bubbles: true }),
    )
    await vi.advanceTimersByTimeAsync(50)
    expect(content(), '禁用触发器轻点应出提示').not.toBeNull()
    vi.useRealTimers()
  })
})
