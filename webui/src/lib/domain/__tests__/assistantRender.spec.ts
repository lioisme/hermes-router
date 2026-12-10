/**
 * UNQUADBIUM_V1 令⑪:助手消息渲染单源的**安全契约**。
 * markdown/HTML/SVG 可渲染;script/事件属性/iframe 一律剥离(XSS 负控)。
 */
import { describe, expect, it } from 'vitest'
import { renderAssistantHtml } from '@/lib/domain/assistantRender'

describe('renderAssistantHtml(调试台助手消息;令⑪)', () => {
  it('markdown 基本面:标题/列表/代码块/链接落 DOM', () => {
    const html = renderAssistantHtml('# 标题\n\n- a\n- b\n\n```js\nconst x = 1\n```\n[链](https://example.com)')
    expect(html).toContain('<h1>')
    expect(html).toContain('<li>')
    expect(html).toContain('<code')
    expect(html).toContain('href="https://example.com"')
    // WO-164 令⑧:外链新标签页
    expect(html).toContain('target="_blank"')
    expect(html).toContain('rel="noopener noreferrer"')
  })

  it('视频/音频可渲染且保留 controls(WO-164 令⑧)', () => {
    const html = renderAssistantHtml(
      '<video src="https://example.com/a.mp4" controls></video>'
      + '<audio src="https://example.com/a.mp3" controls></audio>',
    )
    expect(html).toContain('<video')
    expect(html).toContain('<audio')
    expect(html).toContain('controls')
    expect(html).not.toContain('<script')
  })

  it('XSS 负控:script/事件属性/iframe 全剥离', () => {
    const html = renderAssistantHtml(
      '你好<script>alert(1)</script><img src=x onerror="alert(2)">'
      + '<iframe src="https://evil.example"></iframe><svg onload="alert(3)"><circle r="4"/></svg>',
    )
    expect(html).not.toContain('<script')
    expect(html).not.toContain('onerror')
    expect(html).not.toContain('<iframe')
    expect(html).not.toContain('alert(1)')
    expect(html).toContain('<svg') // SVG 本体可渲(动态画面需求)
    expect(html).toContain('<circle')
  })

  it('AI 动态 SVG 场景:带 style/animation 的 SVG 原样保留', () => {
    const svg = '<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg">'
      + '<style>circle{animation:pulse 1s infinite}</style>'
      + '<circle cx="5" cy="5" r="4" fill="blue"/></svg>'
    const html = renderAssistantHtml(`画一个动态圆:\n${svg}`)
    expect(html).toContain('<svg')
    expect(html).toContain('animation:pulse')
    expect(html).not.toContain('<script')
  })
})
