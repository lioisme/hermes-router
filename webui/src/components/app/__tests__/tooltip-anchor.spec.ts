import { describe, expect, it } from 'vitest'
import { hasActionableTrigger } from '@/lib/float'

/**
 * LUMEN_V1 D7(业主要求⑥:Tooltip 落到最小元素 + 操作时不得「既出提示又可操作」)。
 *
 * 裁决函数住在 `lib/float.ts`(纯函数),这样「四象限」本身可逐例断言;
 * **但「组件面观察不到开合」这条理由已随 STACK_V1 QG-03 失效** —— 单测面不再打桩浮层
 * 四件套,真 Provider + 真件下的显隐由 `tooltip-open-close.spec` 直接断(含触屏档
 * 轻点/点外/Esc/自关四条腿)。本文件因此只剩它本来该管的两件事:裁决纯函数 + 锚点结构合规。
 */

function html(markup: string): HTMLElement {
  const box = document.createElement('div')
  box.innerHTML = markup
  return box
}

describe('hasActionableTrigger (LUMEN D7 / V30)', () => {
  it('interactive-enabled-target-takes-precedence: 可动作触发器只执行动作', () => {
    const root = html('<button id="b">copy</button>')
    expect(hasActionableTrigger(root.querySelector('#b'))).toBe(true)
    // 交互元素的内层(事件 currentTarget 常是内层)也必须被识别 = closest 语义
    const nested = html('<button id="b"><span id="s"><svg id="i"/></span></button>')
    expect(hasActionableTrigger(nested.querySelector('#i'))).toBe(true)
    for (const markup of [
      '<a id="x" href="/k">link</a>',
      '<div id="x" role="switch">toggle</div>',
      '<div id="x" role="menuitem">menu</div>',
      '<input id="x">',
      '<select id="x"></select>',
    ]) {
      const r = html(markup)
      expect(hasActionableTrigger(r.querySelector('#x')), markup).toBe(true)
    }
  })

  it('static-and-disabled-are-hintable: 静态值与禁用件轻点出提示', () => {
    const text = html('<span id="x">12,345</span>')
    expect(hasActionableTrigger(text.querySelector('#x'))).toBe(false)
    const disabled = html('<button id="x" disabled>del</button>')
    expect(hasActionableTrigger(disabled.querySelector('#x'))).toBe(false)
    const ariaDisabled = html('<div id="x" role="button" aria-disabled="true">x</div>')
    expect(hasActionableTrigger(ariaDisabled.querySelector('#x'))).toBe(false)
    expect(hasActionableTrigger(null)).toBe(false)
    expect(hasActionableTrigger(document.createTextNode('t'))).toBe(false)
  })

  it('non-interactive-roles-are-not-actions: 图形/文本图元不吞提示', () => {
    // 热力图格 = role=img + tabindex(可聚焦但无动作)⇒ 仍应轻点出提示
    const cell = html('<div id="x" role="img" tabindex="0"></div>')
    expect(hasActionableTrigger(cell.querySelector('#x'))).toBe(false)
  })
})

/** ── 结构侧门禁:锚点必须落在叶子,原生 title 必须绝迹 ───────────────────── */

const SOURCES = Object.entries(
  import.meta.glob<string>(['../../../{pages,components,oauth}/**/*.vue', '!**/__tests__/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)

/** 业务面 = 基元层(`components/ui/**`)之外。glob 在 brace 展开下会给出
 *  `../../ui/sidebar/X.vue` 这种**丢了 `components/` 段**的键,故过滤式两种形态都吃。 */
const BUSINESS = SOURCES.filter(([file]) => !/(components\/)?ui\//.test(file))

const shortName = (file: string) => file.replace(/^.*\/src\//, '').replace(/^(\.\.\/)+/, '')

describe('浮层锚点合规 (LUMEN D7 / 要求⑥a)', () => {
  /** HTML 小写标签上的 `title`/`:title` = 原生提示(禁);PascalCase 组件的 `title` 是 prop(合法)。
   *  `iframe` 不在列 = 它的 title 是无名文档的**必需可访问名**(邮件预览沙箱),非悬停提示。 */
  const NATIVE_TITLE = /<(button|span|div|a|td|th|svg|path|input|tr|li)\b[^>]*[\s:]title=/

  it('native-title-detector-self-check: 判据命中 HTML 属性,不误伤组件 prop', () => {
    expect(NATIVE_TITLE.test('<button :title="t(\'x\')">')).toBe(true)
    expect(NATIVE_TITLE.test('<span title="hint">')).toBe(true)
    expect(NATIVE_TITLE.test('<PageHeader :title="t(\'x\')">')).toBe(false)
    expect(NATIVE_TITLE.test('<EmptyTitle title-ish>')).toBe(false)
  })

  it('no-native-title: 业务面 HTML 元素零原生 title(浮层唯一实现 = AppTooltip)', () => {
    const bad = BUSINESS
      .filter(([, code]) => NATIVE_TITLE.test(code))
      .map(([file]) => shortName(file))
    expect(bad, `原生 title 回潮:\n${bad.join('\n')}`).toEqual([])
  })

  it('tooltip-anchor-is-leaf: 浮层挂在含动作件的容器上 = 违规', () => {
    // 违例形态:`<AppTooltip><span>文本 <Button/></span></AppTooltip>`
    //   ⇒ 轻点删除钮时动作与提示同时发生,且锚点不是最小元素。
    // 合法形态:浮层直接包动作件(动作优先,提示只在鼠标悬停时出现),
    //          或浮层包纯文本容器(无动作)。
    const blocksOf = (code: string) =>
      [...code.matchAll(/<AppTooltip\b([\s\S]*?)<\/AppTooltip>/g)].map(m => m[1] ?? '')
    const bad = BUSINESS.filter(([, code]) =>
      blocksOf(code).some(b =>
        /^\s*<(span|div)\b/i.test(b.slice(b.indexOf('>') + 1))
        && /<Button\b|<button\b|@click=/.test(b)),
    ).map(([file]) => shortName(file))
    expect(bad, `浮层锚点含动作容器:\n${bad.join('\n')}`).toEqual([])
  })
})
