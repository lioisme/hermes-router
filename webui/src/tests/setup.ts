import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach } from 'vitest'
import { queryClient } from '@/lib/query'
import { ALL_LANGS, loadLocale } from '@/locales'

/**
 * CAESIUM_V1 D10:pinia 全局前置 —— 纯前端偏好(`UI 偏好键(单源见 lib/storage.ts)`)一旦进入布局层
 * (PagerBar / AppShell / 各列表页),「mount 前必须有 active pinia」就不再是各
 * spec 自己的事:40 份 spec 各写一遍 = 漏一份即红。此处统一给一份**新** pinia,
 * spec 内再自行 `setActivePinia` 者照旧覆盖(顺序上后者赢,语义不变)。
 */
beforeEach(() => {
  setActivePinia(createPinia())
})

/**
 * STACK_V1 ST-01:同上一份**新缓存**。vue-query 的实例住在模块单例 `lib/query.ts`
 * (生产只要一份),而上一行的 pinia 每例换新 ⇒ 两层的生命周期不对称:不清 ⇒
 * 后一条用例读到前一条的 mock 结果(旧 `useVendorCatalog` 把缓存放 store 里躲的
 * 就是这一条,它随 ST-01 一起消失,躲法也随之失效)。
 */
afterEach(() => {
  queryClient.clear()
})

// jsdom 缺失的浏览器 API polyfill（ui store 的主题跟随、滚动等）
if (!window.matchMedia) {
  window.matchMedia = (query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  }) as MediaQueryList
}
if (!window.scrollTo) {
  window.scrollTo = () => {}
}
if (!Element.prototype.scrollIntoView) {
  Element.prototype.scrollIntoView = () => {}
}
// HORIZON D2:TruncatedText 截断测量依赖 ResizeObserver,jsdom 未实现
if (typeof globalThis.ResizeObserver === 'undefined') {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver
}

/**
 * QG-03:本文件**不再**打桩浮层四件套(`ui/tooltip`)。
 *
 * 旧形态把四件套整体换成「插槽直传 + 手写 Teleport」桩(内容恒在 DOM),代价是组件面
 * **结构上观察不到开合** —— 凡「必须真挂载 Provider 才能发现」的缺陷(宿主缺失、延迟
 * 时序错、触发器不是叶子、禁用态仍派发)全部只在 e2e 那一层才可能红,而 e2e 是最贵的一层;
 * `tooltip-anchor.spec` 当年因此只能退化成纯函数断言(其文件头自认了这一点)。
 *
 * 现形态 = 真件。两点保持不变(否则一片假失败):
 *  ① reka 的 Portal 缺省把浮层挂到 `document.body` ⇒ `wrapper.text()` 仍不会把提示正文
 *     算进单元格文本;
 *  ② 需要宿主的被测树走 `tests/host.ts::mountInHost`(与 `App.vue` 吃同一份 `lib/float.ts`
 *     延迟常量),要断提示正文的用例先真开(悬停/轻点)再读 ——
 *     见 `tooltip-open-close.spec`(开合腿)与 `cell-tooltip.spec`(内容契约腿)。
 */

/**
 * STACK_V1 IC-03:单测面**一次性预装载五语**。
 *
 * 生产形态里非 zh 词典是按需 chunk(`locales/index.ts::LAZY`),`setLang` 因此可能走
 * 「先装载再翻 locale」的异步腿;而 31 处 `setLang(...)` 用例调用都是同步写法
 * (`beforeEach(() => setLang('zh'))`、循环里 `setLang(l)` 后立刻断言取词)。
 * 这里在装载层面把两者对齐(而不是往 31 处用例里塞 await):预装载完成后
 * `isLocaleLoaded` 恒真 ⇒ `setLang` 恒走同步支 ⇒ 用例语义与装载改造**之前逐字相同**。
 *
 * 代价与边界:这一层掩盖了「异步翻动」那条腿 —— 它由 e2e `i01`(真浏览器 + 生产 dist,
 * 逐语真渲染 + `<html lang>` + 零控制台错误)与 `main.ts` 的挂载前 `bootLocale()` 承担,
 * 不在单测面重复判。
 */
export const LOCALES_READY = Promise.all(
  ALL_LANGS.map(l => loadLocale(l)),
)

await LOCALES_READY

/**
 * NICKEL_V1 D3:jsdom 缺 SVG 文本测量 ⇒ 真 `@unovis` 挂载的坐标轴渲染抛
 * `text.getComputedTextLength is not a function`(unovis `utils/text-measure.js`
 * 在有 canvas 测量上下文时走 canvas,否则回落该方法;jsdom 两样都没有)。
 *
 * 补一枚**常数估计**:本补丁只服务「回连契约」类真挂载用例(它们判的是实例接纳与
 * 事件绑定,不判像素),因此测量精度无关;不打这枚补丁 ⇒ 轴渲染中断会掩盖图表宿主链。
 * 生产面不可达(真浏览器原生实现恒在),故不属「掩盖缺陷」。
 */
if (typeof SVGElement !== 'undefined') {
  const proto = SVGElement.prototype as unknown as Record<string, unknown>
  if (typeof proto.getComputedTextLength !== 'function') {
    proto.getComputedTextLength = function (this: SVGElement): number {
      const text = this.textContent ?? ''
      const size = Number.parseFloat(getComputedStyle(this as unknown as Element).fontSize) || 12
      return text.length * size * 0.6
    }
  }
}
