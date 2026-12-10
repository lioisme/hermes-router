import { describe, expect, it } from 'vitest'
import { buildPlaygroundRequest, playgroundContent, readPlaygroundAttachment, PLAYGROUND_ATTACHMENT_MAX_BYTES } from '@/lib/domain/playground'

/**
 * VANADIUM_V1 D6(第二十一次后令⑤,ADR-VA-2):「思考强度」的 wire 语义必须是**可失败判据**,
 * 且判据不依赖任何 DOM —— 旧形态把这条判据绑在「jsdom 能点开浮层」上,于是控件选型被
 * 测试环境反向决定(用 ToggleGroup 迁就 jsdom)。下移成纯函数后两件事同时成立。
 */
const base = {
  model: 'my-gpt',
  messages: [{ role: 'user' as const, content: 'hi' }],
  temperature: 0.7,
  topP: 1,
  maxTokens: 1024,
  stream: true,
}

describe('playground 请求装配 (VANADIUM_V1 D6)', () => {
  it('default 档 ⇒ reasoning_effort 字段整体缺席(缺省交回上游,V9 能力无关)', () => {
    const out = buildPlaygroundRequest({ ...base, effort: 'default' })
    expect('reasoning_effort' in out, JSON.stringify(out)).toBe(false)
  })

  it('非 default 档 ⇒ 值逐字上行,键名是 wire 标识', () => {
    for (const effort of ['minimal', 'low', 'medium', 'high'] as const) {
      expect(buildPlaygroundRequest({ ...base, effort }).reasoning_effort).toBe(effort)
    }
  })

  it('HOLMIUM_V1 D8:custom 数值档 ⇒ reasoning_effort = 数值串上行(Gemini thinkingBudget 归一形态)', () => {
    for (const n of [2048, 512, 1024]) {
      const out = buildPlaygroundRequest({ ...base, effort: n })
      expect(out.reasoning_effort, `effort=${n} 应逐字为数值串`).toBe(String(n))
    }
  })

  it('HOLMIUM_V1 D8:default 与 custom 互斥 —— default 仍整字段缺席,数值档恒在', () => {
    const def = buildPlaygroundRequest({ ...base, effort: 'default' })
    expect('reasoning_effort' in def).toBe(false)
    const custom = buildPlaygroundRequest({ ...base, effort: 2048 })
    expect('reasoning_effort' in custom).toBe(true)
  })

  it('其余参数与流式旗标照旧(top_p 下划线形态、max_tokens 可缺省)', () => {
    const out = buildPlaygroundRequest({ ...base, effort: 'high', maxTokens: undefined })
    expect(out.top_p).toBe(1)
    expect(out.max_tokens).toBe(undefined)
    expect(out.stream).toBe(true)
    expect(out.model).toBe('my-gpt')
  })

  it('纯文本保留 string，图片/音频/文件走 OpenAI content parts，多路径保真', () => {
    const attachments = [
      { kind: 'image' as const, name: 'sample.png', url: 'data:image/png;base64,cG5n' },
      { kind: 'audio' as const, name: 'clip.mp3', data: 'data:audio/mpeg;base64,YXVkaW8=', format: 'mp3' },
      { kind: 'video' as const, name: 'clip.mp4', url: 'data:video/mp4;base64,dmlkZW8=' },
      { kind: 'file' as const, name: 'doc.pdf', data: 'data:application/pdf;base64,cGRm' },
    ]
    expect(playgroundContent('hello')).toBe('hello')
    expect(playgroundContent('hello', attachments)).toEqual([
      { type: 'text', text: 'hello' },
      { type: 'image_url', image_url: { url: attachments[0]!.url } },
      { type: 'input_audio', input_audio: { data: attachments[1]!.data, format: 'mp3' } },
      { type: 'file', file: { filename: 'clip.mp4', file_data: attachments[2]!.url } },
      { type: 'file', file: { filename: 'doc.pdf', file_data: attachments[3]!.data } },
    ])
    expect(playgroundContent('', [attachments[0]!])).toEqual([
      { type: 'image_url', image_url: { url: attachments[0]!.url } },
    ])
    for (const stream of [true, false]) {
      const messages = [{ role: 'user' as const, content: playgroundContent('hello', attachments) }]
      expect(buildPlaygroundRequest({ ...base, messages, stream, effort: 'default' }).messages).toEqual(messages)
    }
  })

  it('UNTRISEPTIUM 令①:标准参数面 —— 值缺省 = 字段缺席,有值 = 逐字上行', () => {
    const bare = buildPlaygroundRequest({ ...base, effort: 'default', stop: [], presencePenalty: undefined, frequencyPenalty: undefined, seed: undefined, topK: undefined })
    for (const key of ['stop', 'presence_penalty', 'frequency_penalty', 'seed', 'top_k']) {
      expect(key in bare, `${key} 缺省必须缺席`).toBe(false)
    }
    const full = buildPlaygroundRequest({
      ...base, effort: 'default',
      stop: ['END', '###'], presencePenalty: 0.5, frequencyPenalty: -1, seed: 42, topK: 8,
    })
    expect(full.stop).toEqual(['END', '###'])
    expect(full.presence_penalty).toBe(0.5)
    expect(full.frequency_penalty).toBe(-1)
    expect(full.seed).toBe(42)
    expect(full.top_k).toBe(8)
  })

  it('UNTRISEPTIUM 令①:附件读取 —— 图片保名保 data URL;空文件与过大拒收', async () => {
    const file = new File(['png'], 'sample.png', { type: 'image/png' })
    expect(await readPlaygroundAttachment(file)).toEqual({ kind: 'image', name: file.name, url: 'data:image/png;base64,cG5n' })
    await expect(readPlaygroundAttachment(new File([], 'empty.png', { type: 'image/png' }))).rejects.toThrow('attachmentReadFailed')
    await expect(readPlaygroundAttachment(new File([new Uint8Array(PLAYGROUND_ATTACHMENT_MAX_BYTES + 1)], 'large.png', { type: 'image/png' }))).rejects.toThrow('attachmentTooLarge')
  })

  it('UNTRISEPTIUM 令①:音频按形态归一(wav/mp3),未知二进制按 file 附件放行(不阉割)', async () => {
    const wav = new File(['wav'], 'clip.wav', { type: 'audio/wav' })
    expect(await readPlaygroundAttachment(wav)).toEqual({ kind: 'audio', name: 'clip.wav', data: 'data:audio/wav;base64,d2F2', format: 'wav' })
    const mp3 = new File(['mp3'], 'clip.mp3', { type: 'audio/mpeg' })
    expect(await readPlaygroundAttachment(mp3)).toEqual({ kind: 'audio', name: 'clip.mp3', data: 'data:audio/mpeg;base64,bXAz', format: 'mp3' })
    const bin = new File(['pdf'], 'doc.bin', { type: 'application/octet-stream' })
    expect(await readPlaygroundAttachment(bin)).toEqual({ kind: 'file', name: 'doc.bin', data: 'data:application/octet-stream;base64,cGRm' })
    const video = new File(['vid'], 'clip.mp4', { type: 'video/mp4' })
    expect(await readPlaygroundAttachment(video)).toEqual({ kind: 'video', name: 'clip.mp4', url: 'data:video/mp4;base64,dmlk' })
  })
})
