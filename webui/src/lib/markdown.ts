/**
 * 通用 Markdown 渲染单源(WO-164 令⑦/⑧)。
 *
 * marked(GFM) + DOMPurify 净化:HTML/SVG 可渲,script/iframe/事件属性剥离;
 * 外链统一新标签页(`target="_blank" rel="noopener noreferrer"`)。
 * 调试台助手消息与法务页共用本件,禁第二套净化配置。
 */
import DOMPurify from 'dompurify'
import { marked } from 'marked'

marked.setOptions({ gfm: true, breaks: true })

const PURIFY_CONFIG = {
  USE_PROFILES: { html: true, svg: true, svgFilters: true },
  ADD_TAGS: ['video', 'audio', 'source'],
  ADD_ATTR: ['controls', 'preload', 'poster', 'type', 'src'],
  FORBID_TAGS: ['script', 'iframe', 'object', 'embed'],
  FORBID_ATTR: ['onerror', 'onload', 'onclick', 'onmouseover'],
}

DOMPurify.addHook('afterSanitizeAttributes', (node) => {
  if (node.tagName === 'A') {
    const href = node.getAttribute('href') ?? ''
    if (/^https?:\/\//i.test(href)) {
      node.setAttribute('target', '_blank')
      node.setAttribute('rel', 'noopener noreferrer')
    }
  }
})

export function renderMarkdownHtml(content: string): string {
  const html = marked.parse(content ?? '', { async: false })
  return DOMPurify.sanitize(html, PURIFY_CONFIG)
}
