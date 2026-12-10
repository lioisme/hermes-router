/**
 * 调试台请求装配(VANADIUM_V1 D6,第二十一次后令⑤)。
 *
 * 为什么单独成模块:唯一生产理由 = 把「档位 → wire 字段」这条判定从 DOM 交互里摘出来。
 * OSMIUM_V1 D4 曾因「jsdom 开不出 reka Select 浮层」而改用 ToggleGroup,那是让测试环境
 * 决定产品形态(ADR-VA-2 已否决)。判据下移成纯函数后,载体随便换、判定照样可失败。
 *
 * **HOLMIUM_V1 D8(第六十五次业主令⑧「思考强度全量支持」)**:预设枚举之外新增
 * `custom` 数值档 —— canonical `reasoning_effort` 是 `Option<String>` 透传
 * (wire 契约),数值思考强度方言把 thinkingBudget 转成数值串上行(数值档如实存),
 * 旧 UI 只有五枚预设枚举 ⇒ 数值思考强度不可达。custom 档 = 页面浮出数值输入,
 * 装配时 `String(n)` 逐字上行;wire 语义不变,数值串与枚举串同轨。
 */
export const EFFORT_VALUES = ['default', 'minimal', 'low', 'medium', 'high', 'custom'] as const
export type EffortValue = (typeof EFFORT_VALUES)[number]

/** custom 数值档的缺省(页面 NumberInput 预填;数值思考强度方言常用档位) */
export const EFFORT_CUSTOM_DEFAULT = 2048

/**
 * OPAL_V1 D3(第四十三次业主后令③):调试台卡片帧几何单源(DP-01)。
 * **UNQUADUNIUM_V1 令⑨改判**:卡片由「min/max 高度包内容」改为**确定视口高度** ——
 * 旧形没有 height ⇒ 内容少时卡片只有 24rem,页脚大片留白;消息区也不贴底。
 * 现高度 = 视口差(Appbar + 页头 + 底部留白),消息区 flex-1 滚动并贴底。
 */
export const CARD_FRAME = {
  /** 卡片高度下限(移动档不再固定 520px):384px */
  minHeight: '24rem',
  /** 视口自适应(确定高度,不是 max):Appbar + 页头 + 底部留白让出的差 */
  height: 'calc(100dvh - 14rem)',
} as const

import type { ChatContentPart, ChatMessageInput } from '@/api'

export const PLAYGROUND_ATTACHMENT_MAX_BYTES = 4 * 1024 * 1024
export const PLAYGROUND_IMAGE_TYPES = ['image/png', 'image/jpeg', 'image/webp', 'image/gif'] as const
/** 音频输入形态(OpenAI `input_audio` 官方 wav/mp3;其余音频按扩展名透传由上游裁决) */
export const PLAYGROUND_AUDIO_TYPES = ['audio/wav', 'audio/x-wav', 'audio/mpeg', 'audio/mp3'] as const

/**
 * 多模态附件(UNTRISEPTIUM_V1 令①:图片之外补文件与音频 —— 网关入站对
 * content parts 无类型白名单,OpenAI 兼容入口 raw_body 逐字透传,前端不再阉割)。
 *  * image → `image_url`(data URL,既有形态);
 *  * audio → `input_audio`(base64 数据 + wav/mp3 形态);
 *  * 其余(file/pdf/文档)→ `file`(data URL + 文件名)。
 */
export type PlaygroundAttachment =
  | { kind: 'image', name: string, url: string }
  | { kind: 'audio', name: string, data: string, format: string }
  | { kind: 'video', name: string, url: string }
  | { kind: 'file', name: string, data: string }

export function playgroundContent(text: string, attachments: PlaygroundAttachment[] = []): ChatMessageInput['content'] {
  if (attachments.length === 0) return text
  const parts: ChatContentPart[] = text ? [{ type: 'text', text }] : []
  for (const a of attachments) {
    if (a.kind === 'image') parts.push({ type: 'image_url', image_url: { url: a.url } })
    else if (a.kind === 'audio') parts.push({ type: 'input_audio', input_audio: { data: a.data, format: a.format } })
    else if (a.kind === 'video') parts.push({ type: 'file', file: { filename: a.name, file_data: a.url } })
    else parts.push({ type: 'file', file: { filename: a.name, file_data: a.data } })
  }
  return parts
}

/** 单附件读取:图片/音频/视频/文件四分类(4MiB 单件硬顶;空文件拒收) */
export function readPlaygroundAttachment(file: File): Promise<PlaygroundAttachment> {
  if (file.size > PLAYGROUND_ATTACHMENT_MAX_BYTES) return Promise.reject(new Error('attachmentTooLarge'))
  if (file.size === 0) return Promise.reject(new Error('attachmentReadFailed'))
  const isImage = PLAYGROUND_IMAGE_TYPES.some(type => type === file.type)
  const isAudio = PLAYGROUND_AUDIO_TYPES.some(type => type === file.type) || file.type.startsWith('audio/')
  const isVideo = file.type.startsWith('video/')
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => {
      if (typeof reader.result !== 'string' || !reader.result.includes('base64,')) {
        reject(new Error('attachmentReadFailed'))
        return
      }
      if (isImage) {
        resolve({ kind: 'image', name: file.name, url: reader.result })
        return
      }
      if (isAudio) {
        const format = file.type.includes('wav') ? 'wav' : 'mp3'
        resolve({ kind: 'audio', name: file.name, data: reader.result, format })
        return
      }
      if (isVideo) {
        resolve({ kind: 'video', name: file.name, url: reader.result })
        return
      }
      resolve({ kind: 'file', name: file.name, data: reader.result })
    }
    reader.onerror = reader.onabort = () => reject(new Error('attachmentReadFailed'))
    reader.readAsDataURL(file)
  })
}

export type PlaygroundState = {
  model: string
  messages: ChatMessageInput[]
  temperature: number
  topP: number
  maxTokens?: number
  /** 停止序列(OpenAI 标准;空/缺省 = 字段缺席) */
  stop?: string[]
  presencePenalty?: number
  frequencyPenalty?: number
  seed?: number
  topK?: number
  /** 预设枚举(HOLMIUM_V1 D8 增 `custom`)或 custom 数值(custom 选中时由页面注入) */
  effort: EffortValue | number
  stream: boolean
}

/**
 * `effort === 'default'` ⇒ **整个字段缺席**(默认行为交回模型/上游,V9 能力无关:
 * 网关不按模型名裁剪或灰化)。其余(枚举串或 custom 数值)⇒ `String()` 逐字上行
 * —— 枚举串原样、数值串(如 `2048`)为数值思考强度方言的归一形态。
 * UNTRISEPTIUM_V1 令①:stop/penalties/seed/top_k 标准参数面透传(值缺省 = 字段缺席)。
 */
export function buildPlaygroundRequest(s: PlaygroundState) {
  return {
    model: s.model,
    messages: s.messages,
    temperature: s.temperature,
    top_p: s.topP,
    max_tokens: s.maxTokens,
    ...(s.stop !== undefined && s.stop.length > 0 ? { stop: s.stop } : {}),
    ...(s.presencePenalty !== undefined ? { presence_penalty: s.presencePenalty } : {}),
    ...(s.frequencyPenalty !== undefined ? { frequency_penalty: s.frequencyPenalty } : {}),
    ...(s.seed !== undefined ? { seed: s.seed } : {}),
    ...(s.topK !== undefined ? { top_k: s.topK } : {}),
    ...(s.effort === 'default' ? {} : { reasoning_effort: String(s.effort) }),
    stream: s.stream,
  }
}
