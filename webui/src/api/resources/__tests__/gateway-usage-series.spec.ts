import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { gatewayApi } from '@/api'
import { http } from '../../http'

/**
 * T2 回归:门户趋势分组的 wire 参数名必须是 `group_by`。
 *
 * 旧形态把 camelCase `groupBy` 直接透传给 `qs()` ⇒ 后端 Query 提取器只认
 * `group_by`,分组参数被静默丢弃,图表退回「请求数→请求数」单值轨。
 * 本用例钉的是**实际请求 URL**(不是调用参集)—— 参集层无法发现序列化漂移。
 */

const urls: string[] = []

beforeEach(() => {
  urls.length = 0
  http.defaults.adapter = async (config) => {
    urls.push(String(config.url ?? ''))
    return {
      data: { object: 'list', granularity: 'day', points: [], total: 0 },
      status: 200,
      statusText: '',
      headers: {},
      config,
    }
  }
})

afterEach(() => {
  delete (http.defaults as { adapter?: unknown }).adapter
})

describe('gatewayApi.usageSeries wire params', () => {
  it('groupBy model → group_by=model,且不出现 camelCase groupBy', async () => {
    await gatewayApi.usageSeries({
      from: 1_700_000_000,
      to: 1_700_086_400,
      tz_offset_minutes: 480,
      granularity: 'day',
      groupBy: 'model',
    })
    const url = urls[0] ?? ''
    expect(url).toContain('group_by=model')
    expect(url).not.toContain('groupBy=')
    expect(url).toContain('granularity=day')
    expect(url).toContain('tz_offset_minutes=480')
  })

  it('无 groupBy 时不发 group_by(单值轨参数面零膨胀)', async () => {
    await gatewayApi.usageSeries({ granularity: 'hour' })
    const url = urls[0] ?? ''
    expect(url).not.toContain('group_by')
    expect(url).toContain('granularity=hour')
  })
})
