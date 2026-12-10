/**
 * 调试台助手消息渲染单源(UNQUADBIUM_V1 令⑪)。
 *
 * 管道已上收 `lib/markdown.ts`(WO-164 令⑦/⑧:调试台与法务页共用同一净化/外链
 * 策略);本件只保留旧导出名,调用点零改动。
 */
import { renderMarkdownHtml } from '@/lib/markdown'

export function renderAssistantHtml(content: string): string {
  return renderMarkdownHtml(content)
}
