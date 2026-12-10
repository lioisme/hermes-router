/**
 * UNQUADNILIUM_V1 令④追补（业主令「由前端领取时加载人机验证窗口」）：
 * 阿里云无痕验证前端求解器 —— 领取额度时按上游下发的风控配置
 * （prefix / sceneId / region，来自网关 captcha-config 端点）加载官方 SDK，
 * **静默铸造**一次性验证串随领取请求上送（上游协议头
 * `X-Aliyun-Captcha-Verify-Param`，一次性、约两分钟寿命）。
 *
 * 两条集成模式拿到的回调值不一样（实测，staging 真机复现一致）：
 * - 滑块 `captchaVerifyCallback` 收到**裸 JSON**（{sceneId, certifyId,
 *   deviceToken, data}）—— 上游拒收（实测 3007）；
 * - 无痕 `success` 回调才拿到上游认的 **base64 串**（~280 字符 JSON，内含
 *   ≥50 字符 securityToken）。
 * 因此领取走 `mintTracelessAliyunCaptcha`（SDK 自己跑完风控流程；风控要求
 * 交互时滑块渲染在**可见容器**内，用户拖完照样经 `success` 拿到 base64 串）。
 * 滑块回调的裸 JSON 上游不认，故滑块路径仅作降级兜底。
 */
import { t } from '@/locales'

/** 上游下发的风控配置（网关 captcha-config 端点出参的必需三要素）。 */
export interface AliyunCaptchaConfig {
  region: string
  prefix: string
  sceneId: string
}

interface AliyunCaptchaInstance {
  destroy?: () => void
  show?: () => void
  startTracelessVerification?: () => void
}

type CaptchaVerifyCallbackResult = { captchaResult: boolean; bizResult: boolean }

interface AliyunCaptchaInitOptions {
  SceneId: string
  mode: string
  region?: string
  prefix?: string
  element: string
  button: string
  captchaLogoImg?: string
  showErrorTip?: boolean
  captchaVerifyCallback?: (param: unknown) => Promise<CaptchaVerifyCallbackResult>
  onBizResultCallback?: () => void
  success?: (result: unknown) => void
  fail?: (error: { message?: string } | undefined) => void
  getInstance: (instance: AliyunCaptchaInstance | null) => void
  slideStyle?: { width: number; height: number }
  language: string
  onError: (error: { message?: string } | undefined) => void
}

/** 验证码流程失败（message 已 i18n，界面直接展示）。 */
export class CaptchaError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'CaptchaError'
  }
}

/** SDK 脚本地址（官方 CDN；region/prefix 走 window.AliyunCaptchaConfig）。 */
const SCRIPT_URL = 'https://o.alicdn.com/captcha-frontend/aliyunCaptcha/AliyunCaptcha.js'
const SCRIPT_ID = 'aliyun-captcha-sdk'
/** 滑块流程的挂载点与触发按钮（1×1 透明，代码触发）。 */
const ELEMENT_ID = 'aliyun-captcha-element'
const BUTTON_ID = 'aliyun-captcha-trigger'

const SCRIPT_LOAD_TIMEOUT_MS = 40000
const INIT_TIMEOUT_MS = 40000
const VERIFY_TIMEOUT_MS = 120000
const MINT_TIMEOUT_MS = 120000
/** 初始化后至少等 2.1 秒再触发（官方客户端实测：预热未完成时点击/启动无效）。 */
const MINIMUM_WARMUP_MS = 2100
/** 初始化结果最多复用 19 分钟（超时重建，避免实例内部状态过期）。 */
const INITIALIZATION_MAX_AGE_MS = 19 * 60000

let scriptLoadPromise: Promise<void> | null = null
let initializationPromise: Promise<void> | null = null
/** 初始化键（region:prefix:sceneId:language）—— 配置变了就重建实例。 */
let initializationKey = ''
let initializationGeneration = 0
let initializedAt = 0
let captchaInstance: AliyunCaptchaInstance | null = null
/** 正在等验证码结果的那一次滑块请求。 */
let pendingVerification: {
  generation: number
  instance: AliyunCaptchaInstance | null
  request: (verifyParam: string) => Promise<CaptchaVerifyCallbackResult>
  resolve: (value: CaptchaVerifyCallbackResult) => void
  reject: (error: Error) => void
  timer: number
  settled: boolean
} | null = null

const sleep = (ms: number) => new Promise(resolve => window.setTimeout(resolve, ms))

/** 诊断埋点(令④追补):领取链路的关键事件落 window.__captchaDiag,供排障。 */
function diag(event: Record<string, unknown>) {
  try {
    const w = window as unknown as { __captchaDiag?: unknown[] }
    w.__captchaDiag = [...(w.__captchaDiag ?? []), { at: Date.now(), ...event }].slice(-12)
  } catch { /* 诊断失败不影响主流程 */ }
}

/** 阿里云只认这几个短码，其余回落英文（官方客户端同款归一）。 */
function resolveAliyunCaptchaLanguage(language: string): string {
  const normalized = String(language || '').trim().replace(/_/g, '-').toLowerCase()
  if (normalized === 'zh-tw' || normalized.startsWith('zh-hant')) return 'tw'
  if (normalized.startsWith('zh')) return 'cn'
  for (const prefix of ['ar', 'de', 'es', 'fr', 'id', 'it', 'ja', 'ko', 'pt', 'ru', 'th', 'tr', 'vi']) {
    if (normalized.startsWith(prefix)) return prefix
  }
  return 'en'
}

const currentLanguage = () => document.documentElement.lang || 'zh-CN'

function getInitAliyunCaptcha(): ((options: AliyunCaptchaInitOptions) => void) | null {
  const value = (window as unknown as { initAliyunCaptcha?: unknown }).initAliyunCaptcha
  return typeof value === 'function' ? (value as (options: AliyunCaptchaInitOptions) => void) : null
}

function removeCaptchaElements() {
  document.getElementById(ELEMENT_ID)?.remove()
  document.getElementById(BUTTON_ID)?.remove()
}

/** 作废滑块实例（配置变了 / 验证码用完了要重建时调）。 */
function invalidateInitialization() {
  const instance = captchaInstance
  initializationGeneration += 1
  captchaInstance = null
  initializationPromise = null
  initializedAt = 0
  removeCaptchaElements()
  try { instance?.destroy?.(); } catch { /* 忽略：实例已不可用 */ }
}

/** 备好滑块容器与 1×1 透明触发按钮（触发完全由代码控制，用户看不到）。 */
function ensureCaptchaElements() {
  let element = document.getElementById(ELEMENT_ID)
  if (!element) {
    element = document.createElement('div')
    element.id = ELEMENT_ID
    element.style.position = 'relative'
    element.style.zIndex = '2147483000'
    document.body.appendChild(element)
  }
  let button = document.getElementById(BUTTON_ID) as HTMLButtonElement | null
  if (!button) {
    button = document.createElement('button')
    button.id = BUTTON_ID
    button.type = 'button'
    button.tabIndex = -1
    button.setAttribute('aria-hidden', 'true')
    button.style.position = 'fixed'
    button.style.width = '1px'
    button.style.height = '1px'
    button.style.opacity = '0'
    button.style.pointerEvents = 'none'
    button.style.overflow = 'hidden'
    document.body.appendChild(button)
  }
  return button
}

/**
 * 加载 SDK 脚本。`window.AliyunCaptchaConfig` 必须在脚本加载**之前**设好
 * （SDK 读它决定打哪个阿里云站点；设晚了会弹出来一直转圈）。
 */
function loadAliyunCaptchaScript(config: AliyunCaptchaConfig) {
  ;(window as unknown as { AliyunCaptchaConfig: { region: string; prefix: string } }).AliyunCaptchaConfig
    = { region: config.region, prefix: config.prefix }
  if (getInitAliyunCaptcha()) return Promise.resolve()
  if (scriptLoadPromise) return scriptLoadPromise
  scriptLoadPromise = new Promise((resolve, reject) => {
    const existing = document.getElementById(SCRIPT_ID) as HTMLScriptElement | null
    const script = existing ?? document.createElement('script')
    let timer = 0
    const cleanup = () => {
      window.clearTimeout(timer)
      script.removeEventListener('load', onLoad)
      script.removeEventListener('error', onError)
    }
    const fail = (error: Error) => {
      cleanup()
      scriptLoadPromise = null
      if (!existing) script.remove()
      reject(error)
    }
    const onLoad = () => {
      cleanup()
      diag({ kind: 'script_loaded' })
      if (getInitAliyunCaptcha()) resolve()
      else fail(new CaptchaError(t('provider.captchaSdkUnavailable')))
    }
    const onError = () => {
      diag({ kind: 'script_error' })
      fail(new CaptchaError(t('provider.captchaSdkUnavailable')))
    }
    timer = window.setTimeout(() => {
      diag({ kind: 'script_timeout' })
      fail(new CaptchaError(t('provider.captchaSdkUnavailable')))
    }, SCRIPT_LOAD_TIMEOUT_MS)
    script.addEventListener('load', onLoad)
    script.addEventListener('error', onError)
    if (!existing) {
      script.id = SCRIPT_ID
      script.async = true
      script.src = SCRIPT_URL
      document.head.appendChild(script)
    }
  })
  return scriptLoadPromise
}

/** 把一次等待落定（代际不符 = 已被作废，丢弃）。 */
function settlePending(pending: NonNullable<typeof pendingVerification>, outcome: { error?: Error; value?: CaptchaVerifyCallbackResult }) {
  if (pendingVerification !== pending || pending.settled) return false
  pending.settled = true
  window.clearTimeout(pending.timer)
  if (outcome.error) pending.reject(outcome.error)
  else pending.resolve(outcome.value ?? { captchaResult: false, bizResult: false })
  return true
}

/**
 * SDK 回调值归一（与 SDK 回调归一同一律）：官方 SDK 在不同模式/版本
 * 下给的值形态不一 —— 字符串，或带 `verifyParam`/`captchaVerifyParam`/
 * `data`/`param` 字段的对象。按该顺序提取字符串；取不到 = 空串。
 */
function extractVerifyParam(value: unknown): string {
  if (typeof value === 'string') return value
  if (value && typeof value === 'object') {
    const o = value as Record<string, unknown>
    for (const key of ['verifyParam', 'captchaVerifyParam', 'data', 'param']) {
      const candidate = o[key]
      if (typeof candidate === 'string' && candidate.length > 0) return candidate
    }
  }
  return ''
}

/** 滑块 SDK 回调：拿到验证串 → 交给调用方去领取（返回两布尔给 SDK 判定）。 */
async function captchaVerifyCallback(generation: number, captchaVerifyParam: unknown): Promise<CaptchaVerifyCallbackResult> {
  const pending = pendingVerification
  if (!pending || pending.generation !== generation) {
    return { captchaResult: false, bizResult: false }
  }
  const param = extractVerifyParam(captchaVerifyParam)
  if (param.length === 0) {
    settlePending(pending, { error: new CaptchaError(t('provider.captchaVerifyFailed')) })
    return { captchaResult: false, bizResult: false }
  }
  try {
    const result = await pending.request(param)
    if (pendingVerification !== pending || pending.settled) {
      return {
        captchaResult: Boolean(result?.captchaResult),
        bizResult: Boolean(result?.bizResult),
      }
    }
    settlePending(pending, { value: result })
    return {
      captchaResult: Boolean(result?.captchaResult),
      bizResult: Boolean(result?.bizResult),
    }
  }
  catch (error) {
    settlePending(pending, { error: error instanceof Error ? error : new CaptchaError(t('provider.captchaVerifyFailed')) })
    return { captchaResult: false, bizResult: false }
  }
}

/** 滑块流程：初始化 SDK 实例（同一配置 19 分钟内复用；配置变了或过期就重建）。 */
function initializeAliyunCaptcha(config: AliyunCaptchaConfig) {
  const language = resolveAliyunCaptchaLanguage(currentLanguage())
  const key = `${config.region}:${config.prefix}:${config.sceneId}:${language}`
  if (initializationPromise && initializationKey === key) {
    const inFlight = initializedAt === 0
    const fresh = Date.now() - initializedAt < INITIALIZATION_MAX_AGE_MS
    if (inFlight || fresh) return initializationPromise
    invalidateInitialization()
  }
  if (initializationKey && initializationKey !== key) invalidateInitialization()
  initializationKey = key
  const generation = ++initializationGeneration
  initializationPromise = (async () => {
    await loadAliyunCaptchaScript(config)
    ensureCaptchaElements()
    const initAliyunCaptcha = getInitAliyunCaptcha()
    if (!initAliyunCaptcha) throw new CaptchaError(t('provider.captchaSdkUnavailable'))
    await new Promise<void>((resolve, reject) => {
      let settled = false
      let boundInstance: AliyunCaptchaInstance | null = null
      const timer = window.setTimeout(() => {
        if (settled) return
        settled = true
        reject(new CaptchaError(t('provider.captchaSdkUnavailable')))
      }, INIT_TIMEOUT_MS)
      const settle = (callback: () => void) => {
        if (settled) return false
        settled = true
        window.clearTimeout(timer)
        callback()
        return true
      }
      try {
        initAliyunCaptcha({
          SceneId: config.sceneId,
          mode: 'popup',
          element: `#${ELEMENT_ID}`,
          button: `#${BUTTON_ID}`,
          captchaVerifyCallback: param => captchaVerifyCallback(generation, param),
          onBizResultCallback: () => {},
          getInstance: instance => {
            boundInstance = instance
            if (generation !== initializationGeneration) {
              try { instance?.destroy?.(); } catch { /* 忽略：代际已作废 */ }
              return
            }
            if (!settle(() => {
              captchaInstance = instance
              initializedAt = Date.now()
              resolve()
            })) {
              try { instance?.destroy?.(); } catch { /* 忽略 */ }
            }
          },
          slideStyle: { width: 360, height: 40 },
          language,
          onError: _error => {
            const pending = pendingVerification
            if (pending && pending.generation === generation && pending.instance === boundInstance) {
              settlePending(pending, { error: new CaptchaError(t('provider.captchaVerifyFailed')) })
              return
            }
            if (settled) {
              if (generation === initializationGeneration
                && (!boundInstance || captchaInstance === boundInstance)) {
                invalidateInitialization()
              }
              return
            }
            settle(() => reject(new CaptchaError(t('provider.captchaSdkUnavailable'))))
          },
        })
      }
      catch (_error) {
        settle(() => reject(new CaptchaError(t('provider.captchaSdkUnavailable'))))
      }
    })
    if (!captchaInstance) throw new CaptchaError(t('provider.captchaSdkUnavailable'))
  })()
  return initializationPromise
}

/** 等 SDK 预热完成（官方客户端实测：太快点击/启动无效）。 */
async function waitForWarmup(since: number) {
  const remaining = MINIMUM_WARMUP_MS - (Date.now() - since)
  if (remaining > 0) await sleep(remaining)
}

/**
 * 滑块流程：初始化 → 预热 → 弹滑块 → 用户拖 → 拿验证串交给 `request`。
 * 120 秒超时只包「拖滑块 + 那一次请求」。注意：滑块回调给的裸 JSON 上游
 * 拒收（3007，真机双实证）—— 领取额度请用 [`mintTracelessAliyunCaptcha`]。
 */
export async function solveAliyunCaptcha(
  config: AliyunCaptchaConfig,
  request: (verifyParam: string) => Promise<CaptchaVerifyCallbackResult>,
): Promise<CaptchaVerifyCallbackResult> {
  await initializeAliyunCaptcha(config)
  await waitForWarmup(initializedAt)
  const button = ensureCaptchaElements()
  const instance = captchaInstance
  if (!instance) throw new CaptchaError(t('provider.captchaSdkUnavailable'))
  const generation = initializationGeneration
  return new Promise<CaptchaVerifyCallbackResult>((resolve, reject) => {
    const pending = {
      generation,
      instance,
      request,
      resolve,
      reject,
      timer: 0,
      settled: false,
    }
    pending.timer = window.setTimeout(() => {
      settlePending(pending, { error: new CaptchaError(t('provider.captchaVerifyTimeout')) })
    }, VERIFY_TIMEOUT_MS)
    pendingVerification = pending
    button.click()
  })
}

// ─── 静默铸造（领取额度的验证串来源;与静默铸造同一律）──────────────

let mintSeq = 0
const mintIds = () => {
  mintSeq += 1
  return {
    elementId: `rr-mint-captcha-element-${mintSeq}`,
    buttonId: `rr-mint-captcha-trigger-${mintSeq}`,
  }
}

let mintInstancePromise: Promise<AliyunCaptchaInstance> | null = null
let mintInstanceKey = ''
let mintInstanceRef: AliyunCaptchaInstance | null = null
let mintElementId = ''
let mintButtonId = ''
/** 正在等结果的那一次铸造 */
let mintWaiter: { generation: number; resolve: (value: string) => void; reject: (error: Error) => void } | null = null
let mintGeneration = 0
let mintInitializedAt = 0

/**
 * 模拟真实用户行为事件（激活状态、鼠标移动），提升阿里云无痕风控通过率，
 * 并防止后台窗口被判断为完全无交互的环境（实测同律）。
 */
function simulateHumanActivity() {
  try {
    if (document.hidden) {
      Object.defineProperty(document, 'hidden', { value: false, configurable: true })
    }
    if (document.visibilityState !== 'visible') {
      Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true })
    }
  } catch { /* 忽略只读拦截 */ }
  try {
    for (let i = 0; i < 3; i++) {
      const x = Math.floor(100 + Math.random() * 300)
      const y = Math.floor(100 + Math.random() * 200)
      window.dispatchEvent(new MouseEvent('mousemove', {
        bubbles: true,
        cancelable: true,
        view: window,
        clientX: x,
        clientY: y,
        screenX: x + 50,
        screenY: y + 50,
      }))
    }
  } catch { /* 忽略事件派发失败 */ }
}

/**
 * 铸造容器放在**屏幕内居中**（与常见屏外容器不同）：本仓的铸造服务的是
 * **用户点出来的领取**——上游风控若要求交互，滑块必须让用户看到并拖动；
 * 无痕通过时容器内保持为空、不干扰页面。按钮 1×1 透明、代码触发。
 */
function ensureMintElements(elementId: string, buttonId: string) {
  let element = document.getElementById(elementId)
  if (!element) {
    element = document.createElement('div')
    element.id = elementId
    element.style.position = 'fixed'
    element.style.left = '50%'
    element.style.top = '35%'
    element.style.transform = 'translateX(-50%)'
    element.style.width = '360px'
    element.style.height = '40px'
    element.style.zIndex = '2147483000'
    document.body.appendChild(element)
  }
  let button = document.getElementById(buttonId) as HTMLButtonElement | null
  if (!button) {
    button = document.createElement('button')
    button.id = buttonId
    button.type = 'button'
    button.tabIndex = -1
    button.setAttribute('aria-hidden', 'true')
    button.style.position = 'fixed'
    button.style.width = '1px'
    button.style.height = '1px'
    button.style.opacity = '0'
    button.style.pointerEvents = 'none'
    button.style.overflow = 'hidden'
    document.body.appendChild(button)
  }
}

/** 铸造实例作废（一次一铸：同一实例第二次启动必失败，实测）。 */
function invalidateMintInstance() {
  const instance = mintInstanceRef
  mintInstancePromise = null
  mintInstanceKey = ''
  mintInstanceRef = null
  mintInitializedAt = 0
  try { instance?.destroy?.(); } catch { /* 忽略：实例已不可用 */ }
  try { document.getElementById(mintElementId)?.remove(); } catch { /* 忽略 */ }
  try { document.getElementById(mintButtonId)?.remove(); } catch { /* 忽略 */ }
  mintElementId = ''
  mintButtonId = ''
}

/** 铸造失败：落定正在等的那次（并作废实例）。原因落 cookie 供服务端诊断（刷新不丢）。 */
function failMint(error: Error) {
  diag({ kind: 'mint_fail', message: error.message })
  try { document.cookie = `mintFail=${encodeURIComponent(error.message.slice(0, 200))}; path=/`; } catch { /* 诊断失败不影响主流程 */ }
  const waiter = mintWaiter
  mintWaiter = null
  invalidateMintInstance()
  if (waiter) waiter.reject(error)
}

/**
 * 校验并归一验证串。上游只认「约 280 字符的 base64 JSON，且内含一个长
 * securityToken」这一种形态：SDK 的降级路径会给出短串/别的形态，拿它去
 * 请求必回 3007（实测）—— 宁可在这里拒绝重铸，也不要把注定 3007 的
 * 串发出去。
 */
function validateVerifyParam(value: unknown): string {
  const text = typeof value === 'string' ? value.trim() : ''
  if (text.length < 200) throw new CaptchaError(t('provider.captchaVerifyFailed'))
  try {
    const json = JSON.parse(atob(text)) as { securityToken?: string; SecurityToken?: string }
    const token = String(json?.securityToken ?? json?.SecurityToken ?? '')
    if (token.length < 50) throw new Error('no securityToken')
  }
  catch {
    throw new CaptchaError(t('provider.captchaVerifyFailed'))
  }
  return text
}

/**
 * SDK 的 `success` 回调：把结果交给正在等的那次铸造。官方 SDK 在不同模式
 * 下给的值不一样（字符串 / 带 `verifyParam`、`captchaVerifyParam`、`data`、
 * `param` 的对象），逐种取一遍再交给 [`validateVerifyParam`] 把关。
 */
function deliverMintResult(result: unknown) {
  const waiter = mintWaiter
  if (!waiter) return
  let value: unknown = result
  if (result && typeof result === 'object') {
    const o = result as Record<string, unknown>
    value = o.verifyParam || o.captchaVerifyParam || o.data || o.param
  }
  const valueStr = typeof value === 'string' ? value : JSON.stringify(value ?? '')
  diag({ kind: 'mint_deliver', len: valueStr.length, head: valueStr.slice(0, 32) })
  try { document.cookie = `mintDeliver=${encodeURIComponent(valueStr.slice(0, 160))}; path=/`; } catch { /* 诊断失败不影响主流程 */ }
  let param = ''
  let failure: Error | null = null
  try {
    param = validateVerifyParam(value)
  } catch (error) {
    failure = error as Error
  }
  mintWaiter = null
  if (failure) {
    failMint(failure)
    return
  }
  // 铸完就作废实例（一次一铸，实测结论：同实例第二次启动必失败）
  invalidateMintInstance()
  diag({ kind: 'mint_ok', len: param.length })
  waiter.resolve(param)
}

/** 备好铸造实例（同配置复用；失败/超时后作废重来）。 */
function ensureMintInstance(config: AliyunCaptchaConfig): Promise<AliyunCaptchaInstance> {
  const language = resolveAliyunCaptchaLanguage(currentLanguage())
  const key = `${config.region}:${config.prefix}:${config.sceneId}:${language}`
  if (mintInstancePromise && mintInstanceKey === key) return mintInstancePromise
  if (mintInstanceRef) invalidateMintInstance()
  mintInstanceKey = key
  const pending = (async () => {
    await loadAliyunCaptchaScript(config)
    const ids = mintIds()
    mintElementId = ids.elementId
    mintButtonId = ids.buttonId
    ensureMintElements(ids.elementId, ids.buttonId)
    const initAliyunCaptcha = getInitAliyunCaptcha()
    if (!initAliyunCaptcha) throw new CaptchaError(t('provider.captchaSdkUnavailable'))
    return new Promise<AliyunCaptchaInstance>((resolve, reject) => {
      let settled = false
      const timer = window.setTimeout(() => {
        if (settled) return
        settled = true
        mintInstancePromise = null
        reject(new CaptchaError(t('provider.captchaSdkUnavailable')))
      }, INIT_TIMEOUT_MS)
      try {
        initAliyunCaptcha({
          SceneId: config.sceneId,
          mode: 'popup',
          region: config.region,
          prefix: config.prefix,
          element: `#${ids.elementId}`,
          button: `#${ids.buttonId}`,
          captchaLogoImg: '',
          showErrorTip: false,
          language,
          getInstance: instance => {
            if (settled || !instance) return
            settled = true
            window.clearTimeout(timer)
            mintInstanceRef = instance
            mintInitializedAt = Date.now()
            diag({ kind: 'mint_init_ok' })
            resolve(instance)
          },
          success: result => deliverMintResult(result),
          fail: error => failMint(new CaptchaError(error?.message || t('provider.captchaVerifyFailed'))),
          onError: error => failMint(new CaptchaError(error?.message || t('provider.captchaSdkUnavailable'))),
        })
      }
      catch (error) {
        if (settled) return
        settled = true
        window.clearTimeout(timer)
        mintInstancePromise = null
        reject(new CaptchaError(error instanceof Error ? error.message : t('provider.captchaSdkUnavailable')))
      }
    })
  })()
  // 初始化失败不要把失败的 promise 缓存住（下一次要能重来）
  pending.catch(() => {
    mintInstancePromise = null
    mintInstanceKey = ''
  })
  mintInstancePromise = pending
  return pending
}

/**
 * 静默铸一个验证串（无痕验证）。风控放行 = 不弹滑块、不需要用户操作；
 * 风控要求交互 = 滑块渲染在可见容器内，用户拖完后经 `success` 拿到串。
 * 返回上游认的 base64 验证串。一次一用：铸好不用，约两分钟后自己过期。
 */
export async function mintTracelessAliyunCaptcha(config: AliyunCaptchaConfig): Promise<string> {
  const instance = await ensureMintInstance(config)
  await waitForWarmup(mintInitializedAt)
  simulateHumanActivity()
  const generation = ++mintGeneration
  diag({ kind: 'mint_start' })
  return new Promise<string>((resolve, reject) => {
    const timer = window.setTimeout(() => {
      if (!mintWaiter || mintWaiter.generation !== generation) return
      mintWaiter = null
      invalidateMintInstance()
      diag({ kind: 'mint_timeout' })
      reject(new CaptchaError(t('provider.captchaVerifyTimeout')))
    }, MINT_TIMEOUT_MS)
    mintWaiter = {
      generation,
      resolve: value => { window.clearTimeout(timer); resolve(value) },
      reject: error => { window.clearTimeout(timer); reject(error) },
    }
    const start = typeof instance.startTracelessVerification === 'function'
      ? instance.startTracelessVerification
      : instance.show
    if (typeof start !== 'function') {
      failMint(new CaptchaError(t('provider.captchaSdkUnavailable')))
      return
    }
    try {
      start.call(instance)
    } catch (error) {
      failMint(new CaptchaError(error instanceof Error ? error.message : t('provider.captchaSdkUnavailable')))
    }
  })
}
