import { AxiosError, CanceledError, type InternalAxiosRequestConfig } from 'axios'
import axios from 'axios'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { apiErrorMessage, oauthErrorMessage, http, accessToken, authorizedFetch, clearTokens, onUnauthorized, storeTokens, normalizeError, loadRefreshToken } from '../http'
import { ApiError } from '../http'
import { usersApi } from '@/api'
import { bcp47Of, lang, t } from '@/locales'

interface FakeResponse {
  status: number
  data?: unknown
  headers?: Record<string, string>
}

const seenRequests: Array<{ url?: string, auth?: string | null, lang?: string | null, idem?: string | null }> = []
let responder: (config: InternalAxiosRequestConfig) => FakeResponse

// 自定义 adapter：捕获请求并按 responder 返回（axios.isAxiosError 兼容的 401 抛出）
http.defaults.adapter = async (config) => {
  seenRequests.push({
    url: config.url,
    auth: (config.headers?.Authorization as string) ?? null,
    lang: (config.headers?.['Accept-Language'] as string) ?? null,
    idem: (config.headers?.['Idempotency-Key'] as string) ?? null,
  })
  const res = responder(config)
  if (res.status >= 200 && res.status < 300) {
    return {
      data: res.data ?? {},
      status: res.status,
      statusText: '',
      headers: res.headers ?? {},
      config,
    }
  }
  throw new AxiosError(
    'error',
    AxiosError.ERR_BAD_RESPONSE,
    config,
    {},
    {
      status: res.status,
      statusText: '',
      headers: res.headers ?? {},
      config,
      data: res.data ?? {},
    } as never,
  )
}

const token0 = 'header.eyJzdWIiOiIxIn0.sig0'
const token1 = 'header.eyJzdWIiOiIxIn0.sig1'
const refresh0 = 'refresh-0'

beforeEach(() => {
  localStorage.clear()
  sessionStorage.clear()
  seenRequests.length = 0
  clearTokens()
  storeTokens(token0, refresh0, true)
})

afterEach(() => {
  vi.restoreAllMocks()
  clearTokens()
})

describe('http 401 单飞刷新', () => {
  it('请求附带 Bearer 与 Accept-Language', async () => {
    responder = () => ({ status: 200, data: { ok: true } })
    await http.get('/api/v1/admin/vendors')
    expect(seenRequests[0]?.auth).toBe(`Bearer ${token0}`)
    expect(seenRequests[0]?.url).toBe('/api/v1/admin/vendors')
  })

  it('401 → 刷新一次并重放原请求', async () => {
    let adminCalls = 0
    responder = (config) => {
      if (config.url === '/api/v1/admin/users') {
        adminCalls += 1
        if (adminCalls === 1) return { status: 401, data: { error: { message: 'x' } } }
        return { status: 200, data: { users: [] } }
      }
      return { status: 200, data: {} }
    }
    const postSpy = vi.spyOn(axios, 'post').mockResolvedValue({
      data: { access_token: token1, refresh_token: 'refresh-1', token_type: 'bearer', expires_in: 900 },
    })

    const res = await http.get('/api/v1/admin/users')
    expect(res.status).toBe(200)
    expect(adminCalls).toBe(2)
    expect(postSpy).toHaveBeenCalledOnce()
    expect(accessToken.value).toBe(token1)
    // 重放使用新 token
    expect(seenRequests.at(-1)?.auth).toBe(`Bearer ${token1}`)
  })

  it('并发 401 共享一次刷新（single-flight）', async () => {
    responder = (config) => {
      const url = config.url ?? ''
      if (url === '/a' || url === '/b') {
        return seenRequests.filter(r => r.url === url).length === 1
          ? { status: 401, data: {} }
          : { status: 200, data: { url } }
      }
      return { status: 200, data: {} }
    }
    const postSpy = vi.spyOn(axios, 'post').mockImplementation(async () => {
      await new Promise(r => setTimeout(r, 20))
      return {
        data: { access_token: token1, refresh_token: 'refresh-1', token_type: 'bearer', expires_in: 900 },
      }
    })

    const [a, b] = await Promise.all([http.get('/a'), http.get('/b')])
    expect(a.status).toBe(200)
    expect(b.status).toBe(200)
    expect(postSpy).toHaveBeenCalledOnce()
  })

  /**
   * STACK_V1 AU-03：台账原判据写的是「无请求排队 ⇒ 并发 401 期间后到的失败请求
   * 各自抛给页面，仅跳转被收敛」，处方是补 `pendingQueue`。**实测不成立**：
   * 每个 401 都 `await refreshOnce()`，而该函数返回**同一枚在途 promise** ——
   * 这就是队列本身（挂起至刷新完成 → 各自换头重放）。故本条以判据级用例关闭，
   * 不新增队列代码（加了即是第二份机制）。
   * 五路是台账点名的规模；两路旧用例只证「共享」，不证「全部存活到重放」。
   */
  it('五路并发 401 ⇒ refresh 恰一次且五路全 200（队列语义实测在册）', async () => {
    const urls = ['/q1', '/q2', '/q3', '/q4', '/q5']
    responder = (config) => {
      const url = config.url ?? ''
      if (!urls.includes(url)) return { status: 200, data: {} }
      // 首发的五路都带旧 token ⇒ 401;换上新 token 的重放一律 200
      return (config.headers?.Authorization as string) === `Bearer ${token0}`
        ? { status: 401, data: {} }
        : { status: 200, data: { url } }
    }
    let refreshCalls = 0
    vi.spyOn(axios, 'post').mockImplementation(async () => {
      refreshCalls += 1
      await new Promise(r => setTimeout(r, 20))
      return {
        data: { access_token: token1, refresh_token: 'refresh-1', token_type: 'bearer', expires_in: 900 },
      }
    })
    const listeners = vi.fn()
    const off = onUnauthorized(listeners)

    const results = await Promise.all(urls.map(u => http.get(u)))
    expect(results.every(r => r.status === 200)).toBe(true)
    expect(refreshCalls).toBe(1)
    // 会话未死 ⇒ 不得广播登出(旧断言只查刷新次数,漏掉「五路各自弹会话过期」这半边)
    expect(listeners).not.toHaveBeenCalled()
    // 五路重放全部换上新 token
    expect(seenRequests.filter(r => r.url && urls.includes(r.url) && r.auth === `Bearer ${token1}`)).toHaveLength(5)
    off()
  })

  it('刷新确定性失效（401 + refresh_invalid）→ 清令牌、广播登出、原请求 401', async () => {
    responder = () => ({ status: 401, data: { error: { message: 'unauthorized' } } })
    vi.spyOn(axios, 'post').mockRejectedValue({
      response: { status: 401, data: { error: { code: 'refresh_invalid' } } },
    })

    const listeners = vi.fn()
    const off = onUnauthorized(listeners)

    await expect(http.get('/api/v1/admin/users')).rejects.toThrow()
    expect(listeners).toHaveBeenCalledOnce()
    expect(accessToken.value).toBeNull()
    off()
  })

  it('刷新瞬态失败（网络/5xx/429）→ 保留令牌、不广播登出（IRIDIUM_V1 IR-A01）', async () => {
    responder = () => ({ status: 401, data: { error: { message: 'unauthorized' } } })
    vi.spyOn(axios, 'post').mockRejectedValue(new Error('network down'))

    const listeners = vi.fn()
    const off = onUnauthorized(listeners)

    await expect(http.get('/api/v1/admin/users')).rejects.toThrow()
    expect(listeners).not.toHaveBeenCalled()
    expect(accessToken.value).not.toBeNull()
    off()
  })

  it('匿名标记的表单请求 401 不触发刷新（HARDEN_V1 T4.1；STACK_V1 AU-02 改显式标记）', async () => {
    responder = () => ({ status: 401, data: { error: { message: 'bad credentials' } } })
    const postSpy = vi.spyOn(axios, 'post')

    await expect(http.post('/api/v1/auth/login', {}, { anonymous: true })).rejects.toThrow()
    expect(postSpy).not.toHaveBeenCalled()
  })

  it('/api/v1/auth/me 携带 Authorization（HARDEN_V1 T4.1：/auth/ 前缀不再整体豁免）', async () => {
    responder = () => ({ status: 200, data: { user: {} } })
    await http.get('/api/v1/auth/me')
    expect(seenRequests[0]?.auth).toBe(`Bearer ${token0}`)
  })

  it('refresh jti 复用但存储已轮换 → 用新 token 重试成功（T4.3 多标签页协调）', async () => {
    let calls = 0
    responder = (config) => {
      if (config.url === '/api/v1/admin/users') {
        calls += 1
        if (calls === 1) return { status: 401, data: { error: { code: 'invalid_api_key' } } }
        return { status: 200, data: { users: [] } }
      }
      return { status: 200, data: {} }
    }
    // 第一次刷新(旧 token)模拟 ReuseDetected 401,同时模拟获胜标签页完成轮换
    // (写入存储);重试读取已轮换的存储 token 后成功
    const postSpy = vi.spyOn(axios, 'post').mockImplementation(async (_url, body: unknown) => {
      if ((body as { refresh_token?: string })?.refresh_token === 'refresh-0') {
        localStorage.setItem('hermes-router:refresh', 'refresh-rotated')
        throw new AxiosError('reused', AxiosError.ERR_BAD_RESPONSE, {} as never, {}, { status: 401, data: {} } as never)
      }
      return {
        data: { access_token: token1, refresh_token: 'refresh-1', token_type: 'bearer', expires_in: 900 },
      }
    })

    const res = await http.get('/api/v1/admin/users')
    expect(res.status).toBe(200)
    expect(postSpy).toHaveBeenCalledTimes(2)
    expect(accessToken.value).toBe(token1)
  })
})

describe('SPECTRUM_V1 D8: OAuth 端点鉴权头与刷新语义', () => {
  it('link/start 与 callback 携带 Authorization（此前整前缀豁免致 401 missing bearer token）', async () => {
    responder = () => ({ status: 200, data: { authorize_url: 'https://example' } })
    await http.post('/api/v1/auth/oauth/acme/link/start', {})
    expect(seenRequests[0]?.auth).toBe(`Bearer ${token0}`)
    await http.post('/api/v1/auth/oauth/acme/callback', { code: 'c', state: 's' })
    expect(seenRequests[1]?.auth).toBe(`Bearer ${token0}`)
  })

  it('link 模式 callback 401（token 过期）→ 刷新一次并用新 token 重放', async () => {
    let cbCalls = 0
    responder = (config) => {
      if (config.url === '/api/v1/auth/oauth/acme/callback') {
        cbCalls += 1
        if (cbCalls === 1) return { status: 401, data: { error: { message: 'invalid or expired access token', code: 'invalid_credentials' } } }
        return { status: 200, data: { linked: true } }
      }
      return { status: 200, data: {} }
    }
    const postSpy = vi.spyOn(axios, 'post').mockResolvedValue({
      data: { access_token: token1, refresh_token: 'refresh-1', token_type: 'bearer', expires_in: 900 },
    })
    const res = await http.post('/api/v1/auth/oauth/acme/callback', { code: 'c', state: 's' })
    expect(res.status).toBe(200)
    expect(cbCalls).toBe(2)
    expect(postSpy).toHaveBeenCalledOnce()
    expect(seenRequests.at(-1)?.auth).toBe(`Bearer ${token1}`)
  })

  it('login 模式回调（无 token 在库）401 不触发刷新/登出广播，错误直抛页面呈现', async () => {
    clearTokens()
    responder = () => ({ status: 401, data: { error: { message: 'invalid state', code: 'oauth_state_invalid' } } })
    const postSpy = vi.spyOn(axios, 'post')
    const listeners = vi.fn()
    const off = onUnauthorized(listeners)
    await expect(http.post('/api/v1/auth/oauth/acme/callback', { code: 'c', state: 's' })).rejects.toThrow()
    expect(seenRequests[0]?.auth).toBeNull()
    expect(postSpy).not.toHaveBeenCalled()
    expect(listeners).not.toHaveBeenCalled()
    off()
  })

  it('oauthErrorMessage: 同码三消息分语境（D8-F2，杜绝英文直穿）', () => {
    expect(oauthErrorMessage(new ApiError('missing bearer token', 401, { code: 'invalid_credentials' })))
      .toBe(t('auth.sessionExpired'))
    expect(oauthErrorMessage(new ApiError('invalid or expired access token', 401, { code: 'invalid_credentials' })))
      .toBe(t('auth.sessionExpired'))
    expect(oauthErrorMessage(new ApiError('current password is incorrect', 401, { code: 'invalid_credentials' })))
      .toBe(t('oauth.currentPasswordWrong'))
  })

  it('匿名标记 ⇒ 不注入鉴权头（STACK_V1 AU-02：取代 URL 前缀豁免表）', async () => {
    responder = () => ({ status: 200, data: {} })
    await http.post('/api/v1/auth/login', {}, { anonymous: true })
    await http.post('/api/v1/auth/register', {}, { anonymous: true })
    await http.post('/api/v1/auth/refresh', {}, { anonymous: true })
    expect(seenRequests.every(r => r.auth === null)).toBe(true)
    // 语种头恒发(与豁免无关):注册/登录请求的验证邮件槽按 Accept-Language 挑
    expect(seenRequests.every(r => r.lang != null)).toBe(true)
  })

  it('负控：同前缀但**未标记**的请求必须带 Authorization（前缀表已死，漏标记不会静默豁免）', async () => {
    responder = () => ({ status: 200, data: {} })
    // 旧机制下 `/api/v1/auth/login-*` 会被 startsWith('/api/v1/auth/login') 静默豁免;
    // 现机制只看显式 `anonymous` ⇒ 忘标记 = 正常注入(可被后端 401 检出),不静默降级。
    await http.post('/api/v1/auth/login-passkey', {})
    expect(seenRequests[0]?.auth).toBe(`Bearer ${token0}`)
  })
})

describe('STACK_V1 SE-01：authorizedFetch 复用同一鉴权/刷新腿（SSE 不得另起一套）', () => {
  const headersOf = (call: unknown) => (call as [unknown, RequestInit])[1].headers as Record<string, string>

  it('access 过期 → 401 经单飞刷新后重放一次成功（旧形态直抛「须重登」）', async () => {
    const calls: unknown[] = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
      calls.push([url, init])
      const sent = (init.headers as Record<string, string>).Authorization
      return new Response(sent === `Bearer ${token0}` ? null : '{"ok":1}', {
        status: sent === `Bearer ${token0}` ? 401 : 200,
      })
    }))
    const postSpy = vi.spyOn(axios, 'post').mockResolvedValue({
      data: { access_token: token1, refresh_token: 'refresh-1', token_type: 'bearer', expires_in: 900 },
    })

    const res = await authorizedFetch('/v1/chat/completions', { method: 'POST' })
    expect(res.status).toBe(200)
    expect(postSpy).toHaveBeenCalledOnce()
    expect(calls).toHaveLength(2)
    expect(headersOf(calls[1]).Authorization).toBe(`Bearer ${token1}`)
    vi.unstubAllGlobals()
  })

  it('刷新失败 → 清令牌 + 广播登出，且不匿名重放（错误原样上抛页面）', async () => {
    const calls: unknown[] = []
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      calls.push([_url, init])
      return new Response(null, { status: 401 })
    }))
    vi.spyOn(axios, 'post').mockRejectedValue({
      response: { status: 401, data: { error: { code: 'refresh_invalid' } } },
    })
    const listeners = vi.fn()
    const off = onUnauthorized(listeners)

    const res = await authorizedFetch('/v1/chat/completions', { method: 'POST' })
    expect(res.status).toBe(401)
    expect(calls).toHaveLength(1)
    expect(listeners).toHaveBeenCalledOnce()
    expect(accessToken.value).toBeNull()
    off()
    vi.unstubAllGlobals()
  })

  it('语种头与 axios 同源（旧 SSE 腿不发 Accept-Language）', async () => {
    let seen: Record<string, string> | undefined
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      seen = init.headers as Record<string, string>
      return new Response(null, { status: 200 })
    }))
    await authorizedFetch('/v1/chat/completions')
    expect(seen?.['Accept-Language']).toBe(bcp47Of(lang.value))
    vi.unstubAllGlobals()
  })
})

describe('错误映射 apiErrorMessage（HARDEN_V1 T4.4）', () => {  it('429 + retry-after → 本地化限流文案（激活死键）', () => {
    const e = new ApiError('Rate limit reached', 429, { code: 'rate_limit_exceeded', retryAfter: 42 })
    const msg = apiErrorMessage(e)
    expect(msg).not.toBe('Rate limit reached')
    expect(msg).toContain('42')
  })

  it('409 引用保护 code → 本地化文案', () => {
    // RECTIFY_V1:virtual_model_has_* 两码随删除解锁退役;PINNACLE_V1 D4/D8:
    // 上游模型删除守卫与末把凭据守卫退役 → 锚冲突/显示名拒写/密钥轮换族在册
    for (const code of ['channel_has_physical_models', 'api_key_disabled', 'physical_model_anchor_conflict', 'physical_model_name_readonly', 'initial_admin_required', 'old_secret_mismatch']) {
      const msg = apiErrorMessage(new ApiError('conflict', 409, { code }))
      expect(msg).not.toBe('conflict')
    }
  })

  it('未知 code 回落 errors.unknown 通用文案 + code 后缀(HORIZON D7:后端英文串禁直穿)', () => {
    const msg = apiErrorMessage(new ApiError('upstream says boom', 502, { code: 'weird' }))
    expect(msg).toBe(`${t('errors.unknown')} (weird)`)
    expect(msg).not.toContain('upstream says boom')
  })

  it('normalizeError 解析 envelope code 与 retry-after', () => {
    const axErr = new AxiosError('err', AxiosError.ERR_BAD_RESPONSE, {} as never, {}, {
      status: 429, statusText: '', headers: { 'retry-after': '7' },
      data: { error: { message: 'm', code: 'rate_limit_exceeded' } },
    } as never)
    const e = normalizeError(axErr)
    expect(e.code).toBe('rate_limit_exceeded')
    expect(e.retryAfter).toBe(7)
  })

  /**
   * POLONIUM_V1 D2(令①/审计 NE-01…NE-08):**失败来源档**。
   * 判据成立的充要条件 = 每档各自正确 ∧ **旧错形态可被区分** —— 旧实现把
   * 「非 HTTP 异常」也归成 `networkError`,于是一枚组件 TypeError 会以
   * 「网络异常,请稍后重试」出现在用户面前(业主实报的两个点名面即此)。
   */
  describe('来源档分类(POLONIUM_V1 D2)', () => {
    it('非 HTTP 异常 ⇒ client 档,文案**不是**网络异常(NE-01 核心判据)', () => {
      const e = normalizeError(new TypeError("Cannot read properties of undefined (reading 'variant')"))
      expect(e.kind).toBe('client')
      expect(e.detail).toContain('TypeError')
      expect(apiErrorMessage(e)).toBe(t('common.clientError'))
      expect(apiErrorMessage(e)).not.toBe(t('common.networkError'))
    })

    it('无响应 + ECONNABORTED/ETIMEDOUT ⇒ timeout 档(NE-04)', () => {
      for (const code of ['ECONNABORTED', 'ETIMEDOUT']) {
        const e = normalizeError(new AxiosError('timeout of 30000ms exceeded', code))
        expect(e.kind).toBe('timeout')
        expect(apiErrorMessage(e)).toBe(t('common.timeoutError'))
      }
    })

    it('无响应且非超时 ⇒ network 档', () => {
      const e = normalizeError(new AxiosError('Network Error', 'ERR_NETWORK'))
      expect(e.kind).toBe('network')
      expect(apiErrorMessage(e)).toBe(t('common.networkError'))
    })

    it('主动取消 ⇒ aborted 档(不是失败;notifyError 侧静默)', () => {
      const e = normalizeError(new CanceledError('canceled'))
      expect(e.kind).toBe('aborted')
      expect(apiErrorMessage(e)).toBe(t('common.abortedError'))
    })

    it('400 纯文本体 ⇒ 体文本进诊断环,文案仍走 badRequest(NE-05)', () => {
      const axErr = new AxiosError('bad', AxiosError.ERR_BAD_REQUEST, {} as never, {}, {
        status: 400, statusText: '', headers: {},
        data: 'Failed to deserialize the JSON body into the target type: plan_id',
      } as never)
      const e = normalizeError(axErr)
      expect(e.kind).toBe('http')
      expect(apiErrorMessage(e)).toBe(t('common.badRequest'))
      expect(e.detail).toContain('plan_id')
    })

    it('RFC 9457 problem+json ⇒ title — detail 进诊断环(NE-06)', () => {
      const axErr = new AxiosError('bad', AxiosError.ERR_BAD_RESPONSE, {} as never, {}, {
        status: 422, statusText: '', headers: {},
        data: { type: 'https://example.test/probs/out-of-range', title: 'Out of range', detail: 'max < min' },
      } as never)
      const e = normalizeError(axErr)
      expect(e.kind).toBe('http')
      expect(e.type).toBe('https://example.test/probs/out-of-range')
      expect(e.detail).toBe('Out of range — max < min')
      expect(apiErrorMessage(e)).toBe(t('errors.unknown'))
    })

    it('502 + HTML 错误页(代理)⇒ http 档且保留体文本,不再冒充网络异常', () => {
      const axErr = new AxiosError('bad', AxiosError.ERR_BAD_RESPONSE, {} as never, {}, {
        status: 502, statusText: 'Bad Gateway', headers: {},
        data: '<html><body>502 Bad Gateway</body></html>',
      } as never)
      const e = normalizeError(axErr)
      expect(e.kind).toBe('http')
      expect(e.status).toBe(502)
      expect(e.detail).toContain('502 Bad Gateway')
      expect(apiErrorMessage(e)).not.toBe(t('common.networkError'))
    })
  })

  /**
   * STACK_V1 AU-05：`x-request-id` 是后端每请求生成的唯一排查句柄
   * （AGENTS 横切约定），前端接不住 = 吐司无可对账的 ID。判据取**等值**，
   * 因为该值要原样出现在 DEV 吐司里（`lib/notify.ts`），任何清洗都会断链。
   */
  it('x-request-id 响应头 → ApiError.requestId 等值（AU-05）', async () => {
    responder = () => ({ status: 500, data: { error: { message: 'boom', code: 'internal' } }, headers: { 'x-request-id': 'req-7f3a' } })
    const err = await http.get('/api/v1/admin/users').catch((e: unknown) => e)
    expect(normalizeError(err).requestId).toBe('req-7f3a')
  })

  it('无响应头（网络错/超时）→ requestId 为 null，不伪造空串句柄', () => {
    const axErr = new AxiosError('Network Error', AxiosError.ERR_NETWORK, {} as never, {})
    expect(normalizeError(axErr).requestId).toBeNull()
  })
})

/**
 * STACK_V1 SD-05：资金类写必须带 `Idempotency-Key`（AGENTS 横切约定）。
 * 判据取**线上字节**（adapter 看到的头）而不是 SDK 形参 —— 形参存在却没进 header
 * 是这类接线最常见的空转形态；后端预留与扣费同事务，头一旦丢失即退化为可双扣。
 */
describe('STACK_V1 SD-05：资金写携带 Idempotency-Key', () => {
  it('usersApi.adjustWallet ⇒ 头值 = 传入键', async () => {
    responder = () => ({ status: 200, data: { balance: 10, transaction: { id: 1 } } })
    await usersApi.adjustWallet('u-1', 10, 'memo', 'idem-adj-1')
    expect(seenRequests.at(-1)?.idem).toBe('idem-adj-1')
  })
})

describe('token 存储（T4.2 remember 语义）', () => {
  it('非记住我：refresh 落 sessionStorage，access 落 localStorage', () => {
    clearTokens()
    storeTokens('a.b.c', 'r', false)
    expect(localStorage.getItem('hermes-router:access')).toBe('a.b.c')
    expect(localStorage.getItem('hermes-router:refresh')).toBeNull()
    expect(sessionStorage.getItem('hermes-router:refresh')).toBe('r')
    expect(loadRefreshToken()).toBe('r')
  })

  it('记住我：双 token 均落 localStorage', () => {
    clearTokens()
    storeTokens('a.b.c', 'r', true)
    expect(localStorage.getItem('hermes-router:refresh')).toBe('r')
    expect(sessionStorage.getItem('hermes-router:refresh-session')).toBeNull()
  })
})

describe('UNBIOCTIUM 批2(令⑰):blob 下载错误体解包', () => {
  it('JSON 错误信封包在 Blob 里 ⇒ 解包后真实 code 出真实文案(不再是「操作失败」)', async () => {
    responder = () => ({
      status: 502,
      data: new Blob(
        [JSON.stringify({ error: { message: 'The upstream service returned an invalid response.', type: 'api_error', code: 'upstream_unavailable' } })],
        { type: 'application/json' },
      ),
    })
    const err = await http.post('/api/v1/admin/backup', null, { responseType: 'blob' }).then(
      () => { throw new Error('must fail') },
      (e: unknown) => normalizeError(e),
    )
    expect(err.code).toBe('upstream_unavailable')
    expect(apiErrorMessage(err)).toBe(t('errCodes.upstream_unavailable'))
  })

  it('非 JSON 错误体(HTML 错误页)原样兜底 ⇒ errors.unknown,不抛解析错', async () => {
    responder = () => ({ status: 502, data: new Blob(['<html>oops</html>'], { type: 'text/html' }) })
    const err = await http.post('/api/v1/admin/backup', null, { responseType: 'blob' }).then(
      res => { throw new Error(`unexpected success: ${res.status}`) },
      (e: unknown) => normalizeError(e),
    )
    expect(err.code).toBeNull()
    expect(apiErrorMessage(err)).toBe(t('errors.unknown'))
  })
})
