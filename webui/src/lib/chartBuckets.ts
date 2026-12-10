/**
 * 时间窗口均分桶(UNQUADUNIUM_V1 令⑤)。
 *
 * 业主令⑤:「图表要求平均展示同一时间窗口内的数据,而不是按某个单位」——
 * 窗口 3 天时应当是每根针各占 1/24 窗口,而不是只有最后三根针(每天一根)有数据。
 *
 * 输入 = 服务端源桶(带 `start/end` epoch)+ 窗口起止;输出 = 恰好 N 槽,
 * 每槽时长 = `(windowEnd-windowStart)/N`。源桶按**重叠时长**摊入:
 *  * `calls` 按重叠占比分摊(时间线性);
 *  * `success_rate` 按重叠时长加权平均(时间平均,不看调用量);
 *  * `state` 取重叠桶中最坏态(healthy < unknown < flapping < down);
 *  * 无任何重叠 = unknown(灰针,不伪装 0% 也不补绿)。
 *
 * 纯函数:时区由 `windowStart/windowEnd` 的 epoch 决定,调用方零算术。
 */
export interface SourceBucket {
  start: number
  end: number
  calls: number
  success_rate: number | null
  state?: string
  date?: string | null
}

export interface BinnedBucket {
  start: number
  end: number
  date: string | null
  calls: number
  success_rate: number | null
  state: string
}

const WORST: Record<string, number> = { healthy: 0, unknown: 1, flapping: 2, down: 3 }

export function evenBuckets<T extends SourceBucket>(
  src: readonly T[],
  windowStart: number,
  windowEnd: number,
  slots: number,
): BinnedBucket[] {
  if (slots <= 0 || windowEnd <= windowStart) return []
  const span = (windowEnd - windowStart) / slots
  const out: BinnedBucket[] = []
  for (let i = 0; i < slots; i++) {
    const start = windowStart + i * span
    const end = i === slots - 1 ? windowEnd : windowStart + (i + 1) * span
    let calls = 0
    let rateTime = 0
    let rateWeight = 0
    let worst: string | null = null
    let date: string | null = null
    let bestOverlap = 0
    for (const b of src) {
      if (b.end <= b.start) continue
      const overlap = Math.min(end, b.end) - Math.max(start, b.start)
      if (overlap <= 0) continue
      const frac = overlap / (b.end - b.start)
      calls += b.calls * frac
      if (b.success_rate !== null) {
        rateTime += b.success_rate * overlap
        rateWeight += overlap
      }
      if (b.state && WORST[b.state] !== undefined) {
        if (worst === null || WORST[b.state]! > WORST[worst]!) {
          worst = b.state
        }
      }
      if (overlap > bestOverlap) {
        bestOverlap = overlap
        date = b.date ?? null
      }
    }
    out.push({
      start,
      end,
      date,
      calls: Math.round(calls),
      success_rate: rateWeight > 0 ? rateTime / rateWeight : null,
      state: worst ?? 'unknown',
    })
  }
  return out
}
