/**
 * 线路测速(PALLADIUM_V1 D2 → TITANIUM_V1 D5b 单指标化)。
 *
 * **两条被 PALLADIUM 根除的断链**(旧形态对每一条线路恒报「测速失败」,而服务其实可达):
 * ① 地址形状:调用方递给本件的是**网关 Base URL**(含各腿公共目录段,如 `https://h/v1`),
 *    旧实现只做「去尾斜杠 + 拼 `/health`」⇒ 实请求 `https://h/v1/health`。健康腿挂在
 *    **origin 根**(`api/lib.rs` 的 `/health`),而 `GET /v1/{*path}` 绑 `openai_404`
 *    (恒 `404`)⇒ `!res.ok` 必然命中。现 `healthUrlOf` 先把入参折成 origin 再拼路径,
 *    结构上不可能再把目录段当 host 用。
 * ② 跨源可读性:本探针打的是**他域**线路,而 `/health` 只带 `Timing-Allow-Origin`
 *    (它解锁 Resource Timing,不解锁响应读取),本站也刻意不配 CORS(为一枚探针放开
 *    跨源凭据面 = 安全边界位移)。旧形态用缺省 `mode:'cors'` ⇒ 他域线路在 `await` 处
 *    `TypeError` 直接失败。现按同源分流:同源可判状态,异源 `no-cors` ⇒ 不透明响应 =
 *    「网络层通了」。
 *
 * **单一指标 = 总耗时 `totalMs`(不变量 V109,ADR-T2)。** 旧形态另测「首字节 TTFB」并只在
 * 同源可得时显示,拿不到就印「可达」—— 而异源 no-cors 恰是**常态**,于是业主每次看到的
 * 都是两个字「可达」,手里那枚 ms 反而不显示。两档措辞(VE-19「全程 N ms = 噪声」)由本令
 * 推翻:速度值就是要的东西 ⇒ Resource Timing 提取整链退役(零消费方的第二指标不保留)。
 *
 * **失败必须分态**(旧形态把三种事实压进一个空 catch 分支,只剩一句「测速失败」):
 * `unreachable` = 网络层不通(DNS/TLS/拒绝);`bad_response` = 同源但健康腿非 2xx。
 * 两者对用户是不同结论,呈现层按态出词。
 *
 * **为何不并到 axios 实例**(STACK_V1 SD-03):经实例即带 `Authorization`/`Accept-Language`
 * 自定义头 ⇒ 触发 CORS 预检 ⇒ 未配预检的线路从「能量出耗时」退化为「必失败」。
 * 故保留裸 fetch(**匿名**、零自定义头),但错误一律归域(`ApiError`)。
 */
import { ApiError } from '@/api'

export interface LineProbe {
  /** 往返总耗时(毫秒);唯一速度指标,恒有值 */
  totalMs: number
}

/** 测速失败的两类事实(不可合并呈现)。 */
export type ProbeFailure = 'unreachable' | 'bad_response'

/**
 * 入参 = 线路的 Base URL **或** origin;健康腿恒挂 origin 根 ⇒ 先折 origin 再拼路径。
 * 这一步就是旧缺陷的全部体积:`/v1` 目录段从未被当作路径的一部分送到 `/health`。
 */
export function healthUrlOf(baseOrOrigin: string): string {
  return `${new URL(baseOrOrigin).origin}/health`
}

export async function probeLine(baseOrOrigin: string): Promise<LineProbe> {
  const url = healthUrlOf(baseOrOrigin)
  const sameOrigin = new URL(url).origin === window.location.origin
  const started = performance.now()
  let res: Response
  try {
    res = await fetch(url, {
      method: 'GET',
      cache: 'no-store',
      // 异源走 no-cors:不透明响应虽读不到状态,但「能否建立连接」这件事本身可读;
      // 同源保 cors,状态才有意义。
      mode: sameOrigin ? 'cors' : 'no-cors',
    })
  }
  catch {
    throw new ApiError('probe_unreachable', 0, { code: 'probe_unreachable' })
  }
  const totalMs = Math.round(performance.now() - started)
  // 不透明响应的 `status` 恒为 0、`ok` 恒为 false ⇒ 异源不得拿它当「失败」判(那是假阴性)。
  if (sameOrigin && !res.ok) {
    throw new ApiError(`probe_failed_${res.status}`, res.status, { code: 'probe_failed' })
  }
  return { totalMs }
}

/** 把探针抛出的归域错误折成呈现层可判的失败态。 */
export function probeFailureOf(err: unknown): ProbeFailure {
  return err instanceof ApiError && err.code === 'probe_unreachable' ? 'unreachable' : 'bad_response'
}

// ---- RUTHENIUM_V1 D2/V89(业主要求②「按速度和连通性显示对应的颜色」):分档单源 ----
// 阈值与「结果态 → 语义色」映射**只住本件**(V89:行内禁第二份阈值/映射);
// 数字为常量可调,改档须同批更新 probe.spec 断言。
export type ProbeTone = 'success' | 'warning' | 'destructive'

/**
 * 速度分档(毫秒):[优线, 良线],超出良线 = 差。锚点 = 健康腿零业务处理,
 * 总耗时含连接建立(TLS 握手)+ 完整响应 ⇒ 1500/4000 覆盖跨洲链路。
 * TITANIUM D5b:旧 `ttfb` 轨随第二指标一并退役(V109 单指标),分档线取 total 轨不变。
 */
export const PROBE_TIERS = [1500, 4000] as const

/** 连通性照色:快 = success,慢分档 = warning/destructive,不通 = destructive。 */
export function probeToneOf(r: LineProbe | ProbeFailure): ProbeTone | null {
  if (r === 'unreachable' || r === 'bad_response') return 'destructive'
  const [good, fair] = PROBE_TIERS
  return r.totalMs <= good ? 'success' : r.totalMs <= fair ? 'warning' : 'destructive'
}

/** 语义色映射(V89 单源,消费面禁手写色类)。文本位吃**前景支**令牌
 *  (VS-12d:状态色本体过不了 AA,成对前景支才是文本位合规档;destructive 无此限)。 */
export const PROBE_TONE_CLASS: Record<ProbeTone, string> = {
  success: 'text-success-foreground',
  warning: 'text-warning-foreground',
  destructive: 'text-destructive',
}
