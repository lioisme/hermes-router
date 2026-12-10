import { afterEach, describe, expect, it, vi } from 'vitest'
import { ApiError } from '../http'
import { CHAT_REQUEST_MAX_BYTES, serializeChatRequest, streamChatCompletion } from '../sse'

vi.mock('../http', async (importOriginal) => ({
  ...await importOriginal<typeof import('../http')>(),
  authorizedFetch: vi.fn(),
}))

const request = {
  model: 'vm-chat',
  messages: [{ role: 'user' as const, content: [{ type: 'image_url' as const, image_url: { url: 'data:image/png;base64,cG5n' } }] }],
  stream: true,
}

afterEach(() => vi.resetAllMocks())

describe('调试台图片实际请求体', () => {
  it.each([true, false])('stream=%s 保留 parts 并调用相同端点', async (stream) => {
    const { authorizedFetch } = await import('../http')
    const content = stream
      ? 'data: {"choices":[{"delta":{"content":"answer"}}]}\n\ndata: [DONE]\n\n'
      : JSON.stringify({ choices: [{ message: { content: 'answer' } }] })
    vi.mocked(authorizedFetch).mockResolvedValue(new Response(content, { status: 200 }))
    const onDelta = vi.fn()
    await streamChatCompletion({ ...request, stream, signal: new AbortController().signal }, { onDelta })
    const [url, options] = vi.mocked(authorizedFetch).mock.calls[0]!
    expect(url).toBe('/v1/chat/completions')
    expect(JSON.parse(options!.body as string).messages).toEqual(request.messages)
    expect(JSON.parse(options!.body as string).stream_options).toEqual(stream ? { include_usage: true } : undefined)
    expect(onDelta).toHaveBeenCalledWith('answer')
  })

  it('测量完整 JSON UTF-8；恰好上限允许，多一个字节413', () => {
    const base = { ...request, messages: [{ role: 'user' as const, content: '' }] }
    const overhead = new TextEncoder().encode(serializeChatRequest(base)).byteLength
    const text = 'a'.repeat(CHAT_REQUEST_MAX_BYTES - overhead)
    expect(new TextEncoder().encode(serializeChatRequest({ ...base, messages: [{ role: 'user', content: text }] })).byteLength).toBe(CHAT_REQUEST_MAX_BYTES)
    expect(() => serializeChatRequest({ ...base, messages: [{ role: 'user', content: `${text}a` }] })).toThrow(ApiError)
    expect(() => serializeChatRequest({ ...base, messages: [{ role: 'user', content: '图'.repeat(Math.floor(CHAT_REQUEST_MAX_BYTES / 3)) }] })).toThrow(ApiError)
  })

  it('超过限制不发送HTTP；更低服务端413保持原状态', async () => {
    const { authorizedFetch } = await import('../http')
    await expect(streamChatCompletion({ ...request, messages: [{ role: 'user', content: 'x'.repeat(CHAT_REQUEST_MAX_BYTES) }], signal: new AbortController().signal }, { onDelta: vi.fn() })).rejects.toMatchObject({ status: 413 })
    expect(authorizedFetch).not.toHaveBeenCalled()
    vi.mocked(authorizedFetch).mockResolvedValue(new Response('{"error":{"message":"Request body was too large."}}', { status: 413 }))
    await expect(streamChatCompletion({ ...request, signal: new AbortController().signal }, { onDelta: vi.fn() })).rejects.toMatchObject({ status: 413 })
  })
})

describe('UNTRISEPTIUM 令①: 思维链透传消费 + 标准参数面', () => {
  it('流式:reasoning_content/reasoning/thinking 增量归一进入 onReasoning(网关逐字透传,前端合并取值)', async () => {
    const { authorizedFetch } = await import('../http')
    const frames = [
      'data: {"choices":[{"delta":{"reasoning_content":"想"}}]}',
      'data: {"choices":[{"delta":{"reasoning":"考"}}]}',
      'data: {"choices":[{"delta":{"thinking":"中"}}]}',
      'data: {"choices":[{"delta":{"content":"答"}}]}',
      'data: [DONE]',
    ].map(line => `${line}\n\n`).join('')
    vi.mocked(authorizedFetch).mockResolvedValue(new Response(frames, { status: 200 }))
    const onReasoning = vi.fn()
    const onDelta = vi.fn()
    await streamChatCompletion({ ...request, signal: new AbortController().signal }, { onDelta, onReasoning })
    expect(onReasoning).toHaveBeenNthCalledWith(1, '想')
    expect(onReasoning).toHaveBeenNthCalledWith(2, '考')
    expect(onReasoning).toHaveBeenNthCalledWith(3, '中')
    expect(onDelta).toHaveBeenCalledWith('答')
  })

  it('非流式:message.reasoning_content 一次性回调;无订阅零打扰', async () => {
    const { authorizedFetch } = await import('../http')
    vi.mocked(authorizedFetch).mockImplementation(async () => new Response(JSON.stringify({ choices: [{ message: { content: '答', reasoning_content: '推理链' } }] }), { status: 200 }))
    const onReasoning = vi.fn()
    await streamChatCompletion({ ...request, stream: false, signal: new AbortController().signal }, { onDelta: vi.fn(), onReasoning })
    expect(onReasoning).toHaveBeenCalledWith('推理链')
    await expect(streamChatCompletion({ ...request, stream: false, signal: new AbortController().signal }, { onDelta: vi.fn() })).resolves.toBeUndefined()
  })

  it('标准参数序列化:缺省 = 字段缺席;有值 = 逐字上行', () => {
    const bare = JSON.parse(serializeChatRequest({ model: 'm', messages: [], stream: false }))
    for (const key of ['stop', 'presence_penalty', 'frequency_penalty', 'seed', 'top_k']) {
      expect(bare[key], `${key} 缺省必须缺席`).toBeUndefined()
    }
    const full = JSON.parse(serializeChatRequest({
      model: 'm', messages: [], stream: false,
      stop: ['END', '###'], presence_penalty: 0.5, frequency_penalty: -1, seed: 7, top_k: 8,
    }))
    expect(full.stop).toEqual(['END', '###'])
    expect(full.presence_penalty).toBe(0.5)
    expect(full.frequency_penalty).toBe(-1)
    expect(full.seed).toBe(7)
    expect(full.top_k).toBe(8)
  })
})
