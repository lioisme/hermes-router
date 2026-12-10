import { describe, expect, it } from 'vitest'
import { gatewayBaseUrlOf } from '@/lib/domain/ingress'

/**
 * LUMEN_V1 D4(业主要求③):Base URL 由服务端下发的腿路径派生,前端零 `/v1` 字面量。
 * 判据 = 「主接入面命名空间内」的公共目录段求交(末段端点名必须被剥掉)。
 *
 * SELENIUM_V1 D8 改的正是这条判据的**边界**:第四协议(Gemini)按官方契约挂在
 * `/v1beta`,与 OpenAI 系不同前缀。旧规则「全部腿求公共目录」在新腿加入后会把
 * 公共段压成空 ⇒ 用户从接入卡复制到 SDK 的 Base URL 退化成裸 origin(实测)。
 * 新规则 = 只在本命名空间内求交,命名空间 = 第一条腿的首段(服务端登记表序即权威)。
 */
describe('gatewayBaseUrlOf (LUMEN D4 / SELENIUM D8)', () => {
  // 与后端 INGRESS_LEGS 同集(Gemini 两形态在末尾;首行 = 主接入面)
  const LEGS = [
    '/v1/chat/completions',
    '/v1/responses',
    '/v1/messages',
    '/v1beta/models/{model}:generateContent',
    '/v1beta/models/{model}:streamGenerateContent?alt=sse',
    '/v1/images/generations',
  ]

  it('主接入面命名空间内的公共目录(混合他方言前缀不污染)', () => {
    expect(gatewayBaseUrlOf(LEGS, 'https://gw.example')).toBe('https://gw.example/v1')
  })

  it('回归(SELENIUM D8):加入 /v1beta 方言腿后 Base 不得退化为裸 origin', () => {
    // 旧规则在此给出 'https://gw.example'(公共段被压空)= 用户照抄即错
    expect(gatewayBaseUrlOf(LEGS, 'https://gw.example')).not.toBe('https://gw.example')
  })

  it('single leg keeps its own directory', () => {
    expect(gatewayBaseUrlOf(['/v1/messages'], 'http://localhost:8787'))
      .toBe('http://localhost:8787/v1')
  })

  it('命名空间内发散 ⇒ 收窄到共享根,绝不臆造前缀', () => {
    expect(gatewayBaseUrlOf(['/v1/chat/completions', '/v1/x'], 'https://a')).toBe('https://a/v1')
    // 首行所属命名空间之外的腿不参与求交(它们各有官方挂载位,展示仍在清单里)
    expect(gatewayBaseUrlOf(['/v1/x', '/api/health'], 'https://a')).toBe('https://a/v1')
  })

  it('no legs = no base url (未升级后端 ⇒ 接入卡缺位,禁兜底值)', () => {
    expect(gatewayBaseUrlOf([], 'https://a')).toBe('')
  })
})
