import { flushPromises, type DOMWrapper } from '@vue/test-utils'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import ApiKeysPage from '@/pages/ApiKeysPage.vue'
import { authApi, keysApi } from '@/api'
import { usePublicConfigStore } from '@/stores/public-config'
import { t } from '@/locales'

/**
 * 接入面契约链(如实登记,不留双份):
 * LUMEN D4(自证清单)→ STRATUM D7(整洁)→ RHODIUM D7/D14(逐线测速)→
 * OSMIUM D3(一枚统一钮)→ PALLADIUM D2(测速修好 + 失败分态)→
 * **RUTHENIUM_V1 D2(业主要求②:线路管理员单源;测速钮离开线路行;结果按速度与连通性着色)**。
 *
 * ⚠ 本 spec 的一处**施工法变更**(PA-G3 的正面处理):只打**传输层** `fetch`
 * (浏览器能力),探针本体逻辑进被测面 —— 地址形状、同源/异源分流、失败分态
 * 都是真判据。
 *
 * 终态判据(全是业主可见结果):
 *  ① **行数 == 管理员启用线路数,零 origin 行**(V88:运行时上下文不入清单;
 *     旧「当前访问在列首」形态禁回潮);
 *  ② 值由服务端腿清单派生(夹具 `/gw/v1/…` ⇒ 证非写死),全仓前端零 `/v1` 字面量;
 *  ③ 测速打的是各线路的 **origin 根 `/health`**,目录段绝不进路径;
 *  ④ 测速钮全站恰一枚且**坐在卡头 CardAction**(V80),任何行内含钮 = 回潮;
 *  ⑤ 结果落**恒定占位槽**(V59 零位移)且**三态三色**(V89:success/warning/
 *     destructive,映射单源 `lib/probe.ts`);
 *  ⑥ 失败按态出词(`不可达` / `未响应`),禁一句无主语的「测速失败」;
 *  ⑦ 零配置 = 空态卡(SPECTRUM D7 空数据无重试),测速钮禁用;
 *  ⑧ 管理员把当前 origin 登记为线路 = 合法数据(同源 cors 档可取首字节)。
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    authApi: { ...original.authApi, publicConfig: vi.fn() },
    keysApi: { ...original.keysApi, list: vi.fn(), create: vi.fn(), reveal: vi.fn() },
  }
})

const LEGS = [
  { protocol: 'dialect-a', path: '/gw/v1/chat/completions', sample: '{"model":"m","messages":[]}' },
  { protocol: 'dialect-b', path: '/gw/v1/messages', sample: '{"model":"m","max_tokens":8}' },
  { protocol: null, path: '/gw/v1/images/generations', sample: '{"model":"m","prompt":"p"}' },
]
// ZIRCONIUM_V1 D9:`/api/v1/public/config.ingress_lines` = 行对象(origin + 展示名)
const LINES: Array<{ origin: string, name?: string | null }> = [
  { origin: 'https://gw.example.com', name: '主入口' },
  { origin: 'https://alt.example.net:8443', name: null },
]

type FetchCall = { url: string; mode: string; cache: string }

const fetchCalls: FetchCall[] = []

function stubFetch(opt: { rejectFor?: string } = {}): void {
  fetchCalls.length = 0
  vi.stubGlobal('fetch', vi.fn((url: string, init?: { mode?: string, cache?: string }) => {
    const call: FetchCall = { url, mode: init?.mode ?? 'cors', cache: init?.cache ?? '' }
    fetchCalls.push(call)
    if (opt.rejectFor && url.includes(opt.rejectFor)) return Promise.reject(new TypeError('Failed to fetch'))
    const sameOrigin = url.startsWith(`${window.location.origin}/`)
    // 不透明响应 = ok:false / status:0,这正是旧形态误判失败的那一形
    return Promise.resolve({ ok: sameOrigin, status: sameOrigin ? 200 : 0 })
  }))
}

/**
 * TITANIUM_V1 D5b(业主要求⑤ / 不变量 V109):成功态**恒显唯一速度值** = 总耗时。
 * 旧形态在异源 no-cors(= 常态)下印「可达」二字 ⇒ 本判据的形状尺 `\d+ ms`
 * 就是可失败的:回潮成可达性词、或回潮成两档措辞,都当场红。
 * (毫秒数由 `performance.now()` 现量 ⇒ 夹具不钉死数值,钉形状与单源性。)
 */
function expectSpeed(text: string): void {
  expect(text, '成功态必须是「N ms」形状,实得「' + text + '」').toMatch(/^\d+ ms$/)
  expect(text).toBe(t('keys.ingressProbeSpeed', { ms: Number(text.replace(/\D+$/, '')) }))
}

async function mountWith(input: { ingress?: unknown, lines?: Array<{ origin: string, name?: string | null }>, keys?: unknown[] } = {}) {
  setActivePinia(createPinia())
  vi.mocked(authApi.publicConfig).mockResolvedValue({
    brand_name: 'Acme GW',
    registration_enabled: true,
    login_password_enabled: true,
    email_enabled: false,
    oauth: { providers: [] },
    ingress: input.ingress === undefined ? LEGS : input.ingress,
    ingress_lines: input.lines ?? LINES,
  } as never)
  vi.mocked(keysApi.list).mockResolvedValue({ keys: input.keys ?? [], used: 0, limit: 10 } as never)
  const config = usePublicConfigStore()
  await config.fetchPublicConfig()
  // CHROMIUM D6:接入地址值轨改走 `TruncatedText`(单行截断 + 提示)⇒ 需要真
  // `TooltipProvider`;按 QG-03 纪律挂 `tests/host.ts` 的宿主替身,不再打桩浮层。
  const w = mountInHost(ApiKeysPage)
  await flushPromises()
  return w
}

describe('ApiKeysPage 接入方式卡 (RUTHENIUM D2)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    stubFetch()
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('one-row-per-line: 行数 == 启用线路数,零 origin 行,值由腿清单派生', async () => {
    const w = await mountWith()
    const card = w.get('[data-testid="keys-ingress"]')
    const rows = card.findAll('[data-slot="input-group"]')
    expect(rows, '行数必须恰为管理员启用线路数(V88:零「当前访问」行)').toHaveLength(LINES.length)
    // VELUM D8a:值载体 = 组内可换行文本(只读 input 的无声裁切退役)
    const valueOf = (row: DOMWrapper<Element>) =>
      row.get('[data-testid^="keys-line-value-"]').text()
    expect(valueOf(rows[0]!)).toBe('https://gw.example.com/gw/v1')
    expect(valueOf(rows[1]!)).toBe('https://alt.example.net:8443/gw/v1')
    // 派生自公共目录段(`/gw/v1`),不是写死的 `/v1`
    expect(valueOf(rows[0]!)).not.toBe('https://gw.example.com/v1')
    // 运行时上下文不得伪装成线路数据:整卡不得出现未登记的当前 origin
    const values = rows.map(valueOf)
    expect(values, 'location.origin 注入禁回潮(V88)').not.toContain(`${window.location.origin}/gw/v1`)
    w.unmount()
  })

  it('line-set-is-server-driven: 停用即从用户面消失(V57 消费端在位)', async () => {
    const w = await mountWith({ lines: [{ origin: 'https://only.example.com' }] })
    const values = w.get('[data-testid="keys-ingress"]')
      .findAll('[data-slot="input-group"]')
      .map(g => g.get('[data-testid^="keys-line-value-"]').text())
    expect(values).toEqual(['https://only.example.com/gw/v1'])
    // 未下发的线路(= 管理台停用/删除)不得残留在用户面
    expect(values).not.toContain(`${LINES[0]!.origin}/gw/v1`)
    w.unmount()
  })

  /**
   * RUTHENIUM D2 核心地址判据:健康腿挂 **origin 根**,网关 Base URL 的目录段
   * (`/gw/v1`)绝不进路径。
   */
  it('probe-hits-origin-root: 顺序遍历全部线路,探测址恒为各 origin 的 /health', async () => {
    const w = await mountWith()
    await w.get('[data-testid="keys-probe"]').trigger('click')
    await flushPromises()
    expect(fetchCalls.map(c => c.url)).toEqual([
      'https://gw.example.com/health',
      'https://alt.example.net:8443/health',
    ])
    for (const c of fetchCalls) {
      expect(c.url, `目录段漏进健康腿: ${c.url}`).not.toContain('/gw/v1')
      expect(c.cache, '测速不得吃缓存').toBe('no-store')
      // 夹具线路皆异源 ⇒ 全部 no-cors(不透明响应 = 可达证据)
      expect(c.mode, `异源线路必须 no-cors: ${c.url}`).toBe('no-cors')
    }
    w.unmount()
  })

  /** OSMIUM D3 续 + RUTHENIUM D2:恰一枚钮且座位 = 卡头 CardAction(V80)。 */
  it('unified-probe-in-card-action: 一枚钮测全部线路,钮在卡头、不在任何行内', async () => {
    const w = await mountWith()
    const card = w.get('[data-testid="keys-ingress"]')
    const probes = card.findAll('[data-testid="keys-probe"]')
    expect(probes, '统一测速钮必须恰一枚').toHaveLength(1)
    expect(
      card.find('[data-testid="keys-probe-0"]').exists(),
      '逐线路各一枚钮(RHODIUM D7 形态)禁回潮',
    ).toBe(false)
    // 座位判据(业主原话「测速按钮不要在某个线路内」):钮必须是 CardAction 的后代,
    // 且不是任何输入框组合件的后代。
    const action = card.get('[data-slot="card-action"]')
    expect(action.element.contains(probes[0]!.element), '测速钮必须坐在卡头 CardAction').toBe(true)
    for (const group of card.findAll('[data-slot="input-group"]')) {
      expect(group.element.contains(probes[0]!.element), '测速钮不得坐进线路行').toBe(false)
    }

    const slot0 = card.get('[data-testid="keys-probe-slot-0"]')
    expect(slot0.text(), '未测即占位').toBe('—')
    const inputWidth = () =>
      card
        .get('[data-testid="keys-line-0"]')
        .get('[data-testid^="keys-line-value-"]')
        .element.getBoundingClientRect().width
    const before = inputWidth()

    await probes[0]!.trigger('click')
    await flushPromises()
    for (const i of [0, 1]) {
      expectSpeed(card.get(`[data-testid="keys-probe-slot-${i}"]`).text())
    }
    expect(inputWidth(), '结果写入不得推动同框输入框').toBe(before)
    w.unmount()
  })

  /** RUTHENIUM D2:管理员把当前 origin 登记为线路 = 合法数据 ⇒ 同源走 cors(状态可读)。 */
  it('same-origin-line-uses-cors: 当前 origin 被登记时走 cors 档,异源仍 no-cors', async () => {
    const lines: Array<{ origin: string }> = [{ origin: window.location.origin }, { origin: 'https://gw.example.com' }]
    const w = await mountWith({ lines })
    const card = w.get('[data-testid="keys-ingress"]')
    expect(card.findAll('[data-slot="input-group"]')).toHaveLength(2)
    await card.get('[data-testid="keys-probe"]').trigger('click')
    await flushPromises()
    expect(fetchCalls[0]!.url).toBe(`${window.location.origin}/health`)
    expect(fetchCalls[0]!.mode).toBe('cors')
    expect(fetchCalls[1]!.mode).toBe('no-cors')
    // 两档**同一形状**(V109:同源不再给第二指标 ⇒ 「两档措辞」这一类缺陷不可达)
    expectSpeed(card.get('[data-testid="keys-probe-slot-0"]').text())
    expectSpeed(card.get('[data-testid="keys-probe-slot-1"]').text())
    w.unmount()
  })

  /**
   * RUTHENIUM D2/V89:结果槽着色 —— success(destructive 见下例);
   * warning 档的阈值行为由 `probe.spec.ts` 用合成值覆盖(夹具毫秒为常量 7)。
   */
  it('probe-results-are-colored: 可达行 success 槽色,槽内禁中性色残留', async () => {
    const lines: Array<{ origin: string }> = [{ origin: window.location.origin }]
    const w = await mountWith({ lines })
    const card = w.get('[data-testid="keys-ingress"]')
    await card.get('[data-testid="keys-probe"]').trigger('click')
    await flushPromises()
    const slot = card.get('[data-testid="keys-probe-slot-0"]')
    expect(slot.classes(), '可达快线必须吃前景支(V89/VS-12d)').toContain('text-success-foreground')
    expect(slot.classes()).not.toContain('text-destructive')
    w.unmount()
  })

  /** 失败分态 + 连通性照色:网络层不通 = destructive 词 + destructive 色。 */
  it('probe-failures-are-typed: 不可达与未响应分开出词,且着 destructive 色', async () => {
    stubFetch({ rejectFor: 'alt.example.net' })
    const w = await mountWith()
    const card = w.get('[data-testid="keys-ingress"]')
    await card.get('[data-testid="keys-probe"]').trigger('click')
    await flushPromises()
    expectSpeed(card.get('[data-testid="keys-probe-slot-0"]').text())
    expect(card.get('[data-testid="keys-probe-slot-0"]').classes(), '可达行不得染失败色').not.toContain('text-destructive')
    const dead = card.get('[data-testid="keys-probe-slot-1"]')
    expect(dead.text()).toBe(t('keys.ingressProbeUnreachable'))
    expect(dead.classes(), '不可达必须 text-destructive(V89)').toContain('text-destructive')
    w.unmount()
  })

  /**
   * CHROMIUM_V1 D10(业主 R5 原话:「测速时第一个 Base URL 的横线消失,其他的是
   * 不消失直接显示速度,应当全部的 Base URL 一致」)—— 轮次态判据。
   *
   * 旧缺陷的形:结果只按 URL 存 ⇒ 一轮里只有在途行被清空,其余行留**上一轮**旧 ms。
   * 本例用「悬而未决的 fetch」把那个中间态钉住:第二轮开跑、第一条尚未回话时,
   * **全部**行必须同时是占位 —— 任何一行还显示旧速度即红。
   */
  it('probe-round-uniform: 一轮内全部行同态推进,不显示上一轮旧速度(CHROMIUM D10/R5)', async () => {
    const w = await mountWith()
    const card = w.get('[data-testid="keys-ingress"]')
    const slot = (i: number) => card.get(`[data-testid="keys-probe-slot-${i}"]`).text()
    const probeBtn = () => card.get('[data-testid="keys-probe"]')

    // 起手:全部行同为占位
    expect(slot(0)).toBe('—')
    expect(slot(1)).toBe('—')

    // 第一轮完整走完:两行都拿到本轮速度
    await probeBtn().trigger('click')
    await flushPromises()
    expectSpeed(slot(0))
    expectSpeed(slot(1))

    // 第二轮:第一条悬而不决 ⇒ 轮次已自增 ⇒ 两行必须同时回到占位
    let release!: () => void
    const gate = new Promise<boolean>(resolve => { release = () => resolve(false) })
    vi.stubGlobal('fetch', vi.fn((url: string) => {
      if (url.includes('gw.example.com')) return gate
      return Promise.resolve({ ok: false, status: 0 })
    }))
    await probeBtn().trigger('click')
    expect(slot(0), '在途行须显占位').toBe('—')
    expect(slot(1), '未到行不得残留上一轮旧速度(业主点名形态)').toBe('—')

    release()
    await flushPromises()
    expectSpeed(slot(0))
    expectSpeed(slot(1))
    w.unmount()
  })

  it('copy-lives-in-the-field: 复制钮走 InputGroupAddon 且写入对应地址', async () => {
    const w = await mountWith()
    const card = w.get('[data-testid="keys-ingress"]')
    const group = card.get('[data-slot="input-group"]')
    const btn = card.get('[data-testid="keys-copy-line-0"]')
    // 判据 = 钮是输入框组合件的**后代**(旧形态是格内独立按钮 + Tooltip 包裹)
    expect(group.element.contains(btn.element), '复制钮必须在输入框内').toBe(true)
    const writeText = vi.fn()
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    await btn.trigger('click')
    await flushPromises()
    expect(writeText).toHaveBeenCalledWith('https://gw.example.com/gw/v1')
    w.unmount()
  })

  it('no-endpoint-no-curl: 零端点/零样例/零协议旁白;卡头动作必须在位', async () => {
    const w = await mountWith()
    const text = w.get('[data-testid="keys-ingress"]').text()
    for (const leg of LEGS) {
      expect(text, `端点 ${leg.path} 仍在呈现`).not.toContain(leg.path)
      expect(text, `样例 ${leg.sample} 仍在呈现`).not.toContain(leg.sample)
    }
    expect(text).not.toContain('curl')
    // RUTHENIUM D2 反转:卡头动作(V80)= 测速钮的唯一合法座位,缺位 = 回退
    expect(w.get('[data-testid="keys-ingress"]').find('[data-slot="card-action"]').exists(), '卡头 CardAction 必须在位(测速钮宿主)').toBe(true)
    w.unmount()
  })

  it('key-table-above-ingress-card: 卡序不回退 (STRATUM D7)', async () => {
    const w = await mountWith()
    const order = w.findAll('[data-slot="card"]')
      .map(el => el.attributes('data-testid'))
      .filter(Boolean)
    expect(order.indexOf('keys-table')).toBeLessThan(order.indexOf('keys-ingress'))
    w.unmount()
  })

  /**
   * RUTHENIUM D2/Q1:零配置 = **空态卡**(V88 禁注入 origin),测速钮禁用;
   * 腿清单缺失不再影响线路呈现(线路与协议腿是两把正交的尺)。
   */
  it('empty-lines-empty-state: 零配置 = 空态卡,无 origin 行,测速钮禁用', async () => {
    const w = await mountWith({ lines: [] })
    const card = w.get('[data-testid="keys-ingress"]')
    expect(card.findAll('[data-slot="input-group"]'), '零配置必须零行(V88)').toHaveLength(0)
    expect(card.text(), '空态题名').toContain(t('keys.ingressEmptyTitle'))
    expect(card.find('[data-testid="keys-probe"]').attributes('disabled')).toBeDefined()
    w.unmount()
    // 腿缺失 + 有线路:值回落 origin 本身(线路实体即 origin,非猜路径)
    const w2 = await mountWith({ ingress: [] })
    const values = w2.get('[data-testid="keys-ingress"]')
      .findAll('[data-slot="input-group"]')
      .map(g => g.get('[data-testid^="keys-line-value-"]').text())
    expect(values).toEqual(LINES.map(l => l.origin))
    w2.unmount()
  })
})
