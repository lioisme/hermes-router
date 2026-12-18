#!/usr/bin/env node
/**
 * 公开只读面负载探针(近零 CPU/内存验收用)。
 *
 * 用法:
 *   node scripts/perf/public_read_load.mjs http://127.0.0.1:2017 10000 100
 *   参数: baseUrl total concurrency [path]
 *   鉴权面可选:METRICS_TOKEN 环境变量(远端 /metrics 需要时)。
 *
 * 输出:p50/p95/p99、RPS、状态码计数、进程 RSS 前后差值。零依赖。
 */
const base = (process.argv[2] ?? 'http://127.0.0.1:2017').replace(/\/$/, '')
const total = Number(process.argv[3] ?? 10000)
const concurrency = Math.max(1, Number(process.argv[4] ?? 100))
const path = process.argv[5] ?? '/api/v1/public/config'
const metricsHeaders = process.env.METRICS_TOKEN
  ? { authorization: `Bearer ${process.env.METRICS_TOKEN}` }
  : {}

async function rss() {
  try {
    const res = await fetch(`${base}/metrics`, { headers: metricsHeaders })
    if (!res.ok) return null
    const text = await res.text()
    const match = text.match(/^hermes_router_process_rss_bytes\s+(\d+)/m)
    return match ? Number(match[1]) : null
  } catch { return null }
}

const before = await rss()
const latencies = []
const statuses = new Map()
let issued = 0
const started = performance.now()

async function worker() {
  while (issued < total) {
    issued += 1
    const t0 = performance.now()
    try {
      const res = await fetch(`${base}${path}`, { headers: { accept: 'application/json' } })
      await res.arrayBuffer()
      statuses.set(res.status, (statuses.get(res.status) ?? 0) + 1)
    } catch {
      statuses.set('network-error', (statuses.get('network-error') ?? 0) + 1)
    }
    latencies.push(performance.now() - t0)
  }
}

await Promise.all(Array.from({ length: concurrency }, worker))
const elapsed = performance.now() - started
const after = await rss()
latencies.sort((a, b) => a - b)
const pct = p => latencies[Math.min(latencies.length - 1, Math.floor((p / 100) * latencies.length))] ?? 0
const fmt = n => `${n.toFixed(1)}ms`
console.log(`path=${path} total=${total} concurrency=${concurrency} elapsed=${(elapsed / 1000).toFixed(2)}s`)
console.log(`rps=${(total / (elapsed / 1000)).toFixed(1)} p50=${fmt(pct(50))} p95=${fmt(pct(95))} p99=${fmt(pct(99))}`)
console.log(`status=${JSON.stringify(Object.fromEntries([...statuses].sort()))}`)
if (before !== null && after !== null) {
  console.log(`rss=${(before / 1048576).toFixed(1)}MiB→${(after / 1048576).toFixed(1)}MiB Δ=${((after - before) / 1048576).toFixed(1)}MiB`)
} else {
  console.log('rss=unavailable (start the server with HERMES_ROUTER_METRICS_TOKEN or local loopback)')
}
const failed = [...statuses].filter(([s]) => s !== 200)
if (failed.length) {
  console.error(`FAIL  non-200 responses: ${JSON.stringify(Object.fromEntries(failed))}`)
  process.exit(1)
}
console.log('PASS  all responses 200')
