//! lib/load.mjs — 负载驱动原语(k6 缺席时的等价档;零依赖、可复现)。
//! 设计纪律:
//! * **剖面即数据**:每个剖面由 `stages` 描述(时长 + 并发 + 混合比),驱动按
//!   固定时基推进,输出 p50/p95/p99、吞吐、错误率与状态码分布;
//! * **确定性剥离上游噪声**:目标延迟来自 mock 固定 50ms,测得值即网关开销;
//! * **零丢失对账**:剖面前后抓取 `call_logs` 行数增量与 metrics 计数,由调用方比对。

import { sleep } from './util.mjs';

/** 分位(最近秩法;样本已排序)。 */
export function percentile(sorted, p) {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[idx];
}

export class LoadStats {
  constructor() {
    this.latencies = [];
    this.statuses = new Map();
    this.errors = 0;
    this.total = 0;
    this.startedAt = 0;
    this.endedAt = 0;
  }
  record(ms, status) {
    this.total++;
    this.latencies.push(ms);
    this.statuses.set(status, (this.statuses.get(status) ?? 0) + 1);
    if (status === 0 || status >= 500) this.errors++;
  }
  summary(label) {
    const sorted = [...this.latencies].sort((a, b) => a - b);
    const dur = Math.max(1, this.endedAt - this.startedAt);
    const rps = (this.total / dur) * 1000;
    const dist = {};
    for (const [k, v] of [...this.statuses.entries()].sort((a, b) => a[0] - b[0])) dist[k] = v;
    return {
      label,
      requests: this.total,
      rps: Number(rps.toFixed(1)),
      errors: this.errors,
      error_rate: Number(((this.errors / Math.max(1, this.total)) * 100).toFixed(3)),
      p50: percentile(sorted, 50),
      p95: percentile(sorted, 95),
      p99: percentile(sorted, 99),
      max: sorted.length ? sorted[sorted.length - 1] : 0,
      statuses: dist,
    };
  }
}

/**
 * 执行一个剖面:`stages` = [{ vu, ms }];`task(i, vuIdx)` 返回 Promise<{status, ms}>。
 * 恒定并发模型:每阶段按 vu 数维持固定 worker 池,阶段结束切换规模。
 */
export async function runProfile(stages, task) {
  const stats = new LoadStats();
  stats.startedAt = Date.now();
  for (const stage of stages) {
    const deadline = Date.now() + stage.ms;
    const workers = Array.from({ length: stage.vu }, (_, idx) => (async () => {
      while (Date.now() < deadline) {
        const r = await task(idx);
        stats.record(r.ms, r.status);
      }
    })());
    await Promise.all(workers);
  }
  stats.endedAt = Date.now();
  return stats;
}

/** 阶梯吞吐探界:逐阶推进,返回每阶摘要(拐点判定数据源)。 */
export async function runRamp(steps, task) {
  const out = [];
  for (const step of steps) {
    const s = await runProfile([step], task);
    out.push({ ...s.summary(`vu=${step.vu}`), vu: step.vu });
  }
  return out;
}

/** 目标速率驱动(限流精度剖面:精确 N req/min,不依赖并发模型)。 */
export async function runRate({ rpm, durationMs, task }) {
  const interval = 60000 / rpm;
  const stats = new LoadStats();
  stats.startedAt = Date.now();
  const deadline = stats.startedAt + durationMs;
  let next = stats.startedAt;
  while (Date.now() < deadline) {
    const now = Date.now();
    if (now < next) { await sleep(Math.min(5, next - now)); continue; }
    next += interval;
    const r = await task();
    stats.record(r.ms, r.status);
  }
  stats.endedAt = Date.now();
  return stats;
}
