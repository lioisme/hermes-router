/**
 * API 协议展示名单源(2026-12-09 业主要求②「协议命名统一标准」)。
 *
 * wire 名(`Protocol::as_str()`,kebab-case)是 API 契约与 DB 值,**不得**改;
 * 用户面一律经本表取展示名,禁止在模板里直接渲染 wire 名。新增协议 = 在
 * `PROTOCOL_LABELS` 补一行五语词条(缺词条回落 wire 名,但契约测试会报红)。
 */
import { t, type MessageKey } from '@/locales'

/** wire 名 → 五语词条(键域 = locales 的 `protocols.*`)。 */
export const PROTOCOL_LABELS: Readonly<Record<string, MessageKey>> = {
  'openai-completions': 'protocols.openaiCompletions',
  'openai-responses': 'protocols.openaiResponses',
  'anthropic-messages': 'protocols.anthropicMessages',
  gemini: 'protocols.gemini',
  'openai-images': 'protocols.openaiImages',
  'openai-speech': 'protocols.openaiSpeech',
  'openai-videos': 'protocols.openaiVideos',
}

/** 协议 wire 名 → 当前语言展示名。未知 wire 回落原串,调用方仍可显示。 */
export function protocolLabel(wire: string): string {
  const key = PROTOCOL_LABELS[wire]
  return key ? t(key) : wire
}
