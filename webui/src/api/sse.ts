import { ApiError, authorizedFetch } from './http'
import { endpoints } from './endpoints'

export type ChatContentPart =
  | { type: 'text', text: string }
  | { type: 'image_url', image_url: { url: string } }
  /** 音频输入(OpenAI 兼容 `input_audio`;base64 数据) */
  | { type: 'input_audio', input_audio: { data: string, format: string } }
  /** 文件输入(OpenAI 兼容 `file`;`file_data` = data URL) */
  | { type: 'file', file: { filename?: string, file_data: string } }

export interface ChatMessageInput {
  role: 'system' | 'user' | 'assistant'
  content: string | ChatContentPart[]
}

/** 推理面硬顶8MiB；更低的管理员配置仍由服务端413裁决。 */
export const CHAT_REQUEST_MAX_BYTES = 8 * 1024 * 1024

export interface ChatUsage {
  prompt_tokens: number
  completion_tokens: number
  total_tokens: number
}

export interface StreamChatOptions {
  model: string
  messages: ChatMessageInput[]
  temperature?: number
  top_p?: number
  max_tokens?: number
  /** 停止序列(OpenAI 标准;透传) */
  stop?: string[]
  presence_penalty?: number
  frequency_penalty?: number
  seed?: number
  /** top_k(OpenAI 兼容扩展;透传) */
  top_k?: number
  /**
   * 思考强度档位(RHODIUM_V1 D4,业主要求④)。**通用 wire 串**:经 canonical
   * `reasoning_effort` 与各方言映射(openai-responses → `reasoning.effort`、
   * anthropic → `thinking.budget_tokens`)送达,未知参数由 `extra` flatten 原样透传。
   * 缺省 = 不发送该字段(不伪造能力;模型不支持时由上游错误透传兜底 = V9)。
   */
  reasoning_effort?: string
  stream: boolean
  signal: AbortSignal
}

export interface StreamChatCallbacks {
  onDelta: (text: string) => void
  /** 思维链增量(UNTRISEPTIUM_V1 令①:网关逐字透传上游 reasoning_content/
   *  reasoning/thinking 扩展字段,此前前端只消费 content = 阉割了思考可见性) */
  onReasoning?: (delta: string) => void
  onUsage?: (usage: ChatUsage) => void
  /** 回程模型标识(首帧/信封各一次;呈现层据此在气泡上署名) */
  onModel?: (model: string) => void
  /** 结束原因(OpenAI finish_reason: stop/length/…;`length` = 输出被截断) */
  onFinish?: (reason: string) => void
  /** 仅非流式：一次性回调整段回复 */
  onMessage?: (content: string) => void
}

interface StreamChunk {
  /** RHODIUM_V1 D4(业主要求④):回程模型标识。非流式 = 网关改写为平台模型名
   *  (`gateway.rs::build_chat_response`);流式 = SSE 帧原样透传的 model。 */
  model?: string
  choices?: Array<{
    delta?: {
      content?: string | null
      reasoning_content?: string | null
      reasoning?: string | null
      thinking?: string | null
    }
    message?: {
      content?: string | null
      reasoning_content?: string | null
      reasoning?: string | null
      thinking?: string | null
    }
    finish_reason?: string | null
  }>
  usage?: ChatUsage | null
}

/** 思维链字段归一(三方言:DeepSeek 系 reasoning_content / OpenRouter reasoning /
 *  Anthropic thinking;网关逐字透传,前端只做取值合并) */
function reasoningOf(obj: { reasoning_content?: string | null, reasoning?: string | null, thinking?: string | null } | undefined): string | null {
  const v = obj?.reasoning_content ?? obj?.reasoning ?? obj?.thinking
  return typeof v === 'string' && v.length > 0 ? v : null
}

/** SSE 行解析器：处理 data: 行与跨 chunk 截断；独立导出便于单测 */
export function createSseLineParser(onData: (payload: string) => void) {
  let buffer = ''
  return {
    push(chunk: string) {
      buffer += chunk
      let idx: number
      while ((idx = buffer.indexOf('\n')) >= 0) {
        const line = buffer.slice(0, idx).replace(/\r$/, '')
        buffer = buffer.slice(idx + 1)
        if (line.startsWith('data:')) {
          onData(line.slice(5).trim())
        }
        // 空行 / 注释(: keep-alive) / event: 等字段按协议忽略
      }
    },
    /** 流结束时冲洗残余（无换行结尾的 data 行） */
    flush() {
      if (buffer.startsWith('data:')) {
        onData(buffer.slice(5).trim())
      }
      buffer = ''
    },
  }
}

async function parseErrorResponse(res: Response): Promise<ApiError> {
  const retryAfter = Number(res.headers.get('retry-after')) || null
  try {
    const body = (await res.json()) as { error?: { message?: string; type?: string; code?: string } }
    const message = body?.error?.message
    if (message) {
      return new ApiError(message, res.status, { code: body.error?.code ?? null, type: body.error?.type ?? null, retryAfter })
    }
  }
  catch { /* 非 JSON 响应体 */ }
  // POLONIUM_V1 D2(NE-07):非 JSON 错误体(代理 HTML / 网关页)不再标 `networkError` ——
  // 那是「没有响应」的档,会把 502/代理页伪装成网络故障。归 `http` 档并保留状态码,
  // 文案回落 errors.unknown(诊断原文由调用侧记录)。
  return new ApiError('httpError', res.status, { kind: 'http', retryAfter, detail: res.statusText || null })
}

/**
 * 调用 POST /v1/chat/completions（REST 端点）。
 * stream=true 时逐块读取 SSE 并回调 onDelta；计费由服务端 Tee，断开不影响落账。
 */
export function serializeChatRequest(opts: Omit<StreamChatOptions, 'signal'>): string {
  const body: Record<string, unknown> = {
    model: opts.model,
    messages: opts.messages,
    stream: opts.stream,
  }
  if (opts.stream) body.stream_options = { include_usage: true }
  if (opts.temperature !== undefined) body.temperature = opts.temperature
  if (opts.top_p !== undefined) body.top_p = opts.top_p
  if (opts.max_tokens !== undefined) body.max_tokens = opts.max_tokens
  if (opts.stop !== undefined && opts.stop.length > 0) body.stop = opts.stop
  if (opts.presence_penalty !== undefined) body.presence_penalty = opts.presence_penalty
  if (opts.frequency_penalty !== undefined) body.frequency_penalty = opts.frequency_penalty
  if (opts.seed !== undefined) body.seed = opts.seed
  if (opts.top_k !== undefined) body.top_k = opts.top_k
  if (opts.reasoning_effort !== undefined) body.reasoning_effort = opts.reasoning_effort
  const serialized = JSON.stringify(body)
  if (new TextEncoder().encode(serialized).byteLength > CHAT_REQUEST_MAX_BYTES) {
    throw new ApiError('Request body was too large.', 413)
  }
  return serialized
}

export async function streamChatCompletion(
  opts: StreamChatOptions,
  cb: StreamChatCallbacks,
): Promise<void> {
  const body = serializeChatRequest(opts)

  // 鉴权与刷新语义走 authorizedFetch 单源(STACK_V1 SE-01):此处禁再自拼 Authorization
  const res = await authorizedFetch(endpoints.chatCompletions, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Accept: opts.stream ? 'text/event-stream' : 'application/json',
    },
    body,
    signal: opts.signal,
  })

  if (!res.ok) {
    throw await parseErrorResponse(res)
  }

  if (!opts.stream) {
    const json = (await res.json()) as StreamChunk
    const content = json.choices?.[0]?.message?.content ?? ''
    const reasoning = reasoningOf(json.choices?.[0]?.message)
    if (json.model) cb.onModel?.(json.model)
    if (json.usage && cb.onUsage) cb.onUsage(json.usage)
    if (reasoning && cb.onReasoning) cb.onReasoning(reasoning)
    const finish = json.choices?.[0]?.finish_reason
    if (finish && cb.onFinish) cb.onFinish(finish)
    if (content) {
      if (cb.onMessage) cb.onMessage(content)
      else cb.onDelta(content)
    }
    return
  }

  if (!res.body) {
    throw new ApiError('networkError', 0)
  }

  const reader = res.body.getReader()
  const decoder = new TextDecoder()
  const parser = createSseLineParser((payload) => {
    if (payload === '[DONE]') return
    try {
      const chunk = JSON.parse(payload) as StreamChunk
      const choice = chunk.choices?.[0]
      const delta = choice?.delta?.content
      if (delta) cb.onDelta(delta)
      const reasoning = reasoningOf(choice?.delta)
      if (reasoning && cb.onReasoning) cb.onReasoning(reasoning)
      if (chunk.model) cb.onModel?.(chunk.model)
      if (chunk.usage && cb.onUsage) cb.onUsage(chunk.usage)
      const finish = choice?.finish_reason
      if (finish && cb.onFinish) cb.onFinish(finish)
    }
    catch { // 忽略无法解析的心跳/注释帧
    }
  })

  while (true) {
    const { done, value } = await reader.read()
    if (done) break
    parser.push(decoder.decode(value, { stream: true }))
  }
  parser.flush()
}
