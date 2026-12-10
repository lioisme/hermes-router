import { describe, expect, it } from 'vitest'
import { ApiError, normalizeError } from '../http'
import { createSseLineParser } from '../sse'

describe('createSseLineParser', () => {
  it('解析多行 data 与 [DONE]', () => {
    const payloads: string[] = []
    const parser = createSseLineParser(p => payloads.push(p))
    parser.push('data: {"a":1}\ndata: [DONE]\n')
    expect(payloads).toEqual(['{"a":1}', '[DONE]'])
  })

  it('处理跨 chunk 截断的行', () => {
    const payloads: string[] = []
    const parser = createSseLineParser(p => payloads.push(p))
    parser.push('data: {"to')
    parser.push('ken":42}\ndata: x\n')
    expect(payloads).toEqual(['{"token":42}', 'x'])
  })

  it('忽略注释、event: 字段与空行', () => {
    const payloads: string[] = []
    const parser = createSseLineParser(p => payloads.push(p))
    parser.push(': keep-alive\n\n event: ping\ndata: y\n')
    expect(payloads).toEqual(['y'])
  })

  it('flush 冲洗无换行结尾的 data 行', () => {
    const payloads: string[] = []
    const parser = createSseLineParser(p => payloads.push(p))
    parser.push('data: last')
    parser.flush()
    expect(payloads).toEqual(['last'])
  })

  it('容忍 CRLF 行尾', () => {
    const payloads: string[] = []
    const parser = createSseLineParser(p => payloads.push(p))
    parser.push('data: a\r\ndata: b\r\n')
    expect(payloads).toEqual(['a', 'b'])
  })
})

describe('normalizeError', () => {
  it('解析 OpenAI envelope', () => {
    const err = normalizeError({
      isAxiosError: true,
      response: {
        status: 404,
        data: { error: { message: 'model not found', type: 'invalid_request_error', code: 'model_not_found' } },
        headers: {},
      },
    })
    expect(err).toBeInstanceOf(ApiError)
    expect(err.status).toBe(404)
    expect(err.code).toBe('model_not_found')
    expect(err.message).toBe('model not found')
  })

  it('admin 端点纯文本 422 → 请求格式有误', () => {
    const err = normalizeError({
      isAxiosError: true,
      response: { status: 422, data: 'type mismatch', headers: {} },
    })
    expect(err.status).toBe(422)
    expect(err.message).toBe('badRequest')
  })

  it('429 携带 Retry-After', () => {
    const err = normalizeError({
      isAxiosError: true,
      response: {
        status: 429,
        data: { error: { message: 'rate limited', code: 'rate_limit_exceeded' } },
        headers: { 'retry-after': '17' },
      },
    })
    expect(err.status).toBe(429)
    expect(err.retryAfter).toBe(17)
  })

  it('网络错误 status=0', () => {
    const err = normalizeError({ isAxiosError: true, response: undefined })
    expect(err.status).toBe(0)
  })
})
