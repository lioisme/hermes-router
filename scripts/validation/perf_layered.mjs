#!/usr/bin/env node
/**
 * perf_layered.mjs — TELLURIUM H7.1 分层性能测量(目标机 = 2 核 Linux)。
 *
 * 三档口径(彼此独立,禁把空闲读数与压测读数混算):
 *  1) 空闲:采样进程 RSS 与 CPU%(默认 5 分钟,每 5s 一点);
 *  2) 单路/吞吐:对网关 URL 施加固定并发,量 RPS 与进程 CPU%;
 *  3) nginx 对照:同一压测器打 nginx URL,输出 RPS 比值(闸值 = 网关 ≥ 2× nginx)。
 *
 * 进程读数走 /proc(仅 Linux;目标机口径)。`--ssh host` 时通过 ssh 读远端 /proc,
 * HTTP 压测仍在本机执行(远端 URL 需从本机可达)。
 *
 * 用法:
 *   node scripts/validation/perf_layered.mjs --pid 123 --minutes 5
 *   node scripts/validation/perf_layered.mjs --ssh root@2core --pid 123 \
 *     --load-url http://2core:8080/v1/models --nginx-url http://2core:8081/
 *
 * 退出码:0 = 打印读数(是否达标由人按 PERFORMANCE_BUDGET_V1 判);
 *         2 = 参数/平台错误(不得静默给假读数)。
 */
import { execFileSync } from 'node:child_process'

const args = process.argv.slice(2)
function opt(name, fallback = undefined) {
  const i = args.indexOf(`--${name}`)
  return i >= 0 ? args[i + 1] : fallback
}
const pid = opt('pid')
const ssh = opt('ssh')
const minutes = Number(opt('minutes', '5'))
const loadUrl = opt('load-url')
const nginxUrl = opt('nginx-url')
const concurrency = Number(opt('concurrency', '10'))
const seconds = Number(opt('seconds', '10'))

if (!pid) {
  console.error('缺 --pid <网关进程号>(目标机 /proc 口径)')
  process.exit(2)
}

function readRemote(path) {
  if (ssh) return execFileSync('ssh', [ssh, `cat ${path}`], { encoding: 'utf8' })
  return execFileSync('cat', [path], { encoding: 'utf8' })
}

function available() {
  try {
    readRemote(`/proc/${pid}/stat`)
    return true
  } catch {
    return false
  }
}

if (!available()) {
  console.error('读不到 /proc/<pid>;本脚本只支持 Linux 目标机(或 --ssh 到目标机)')
  process.exit(2)
}

const CLK_TCK = 100

function sample() {
  const stat = readRemote(`/proc/${pid}/stat`).trim()
  // comm 可含空格:取最后一个 ')',其后字段序固定。
  const rest = stat.slice(stat.lastIndexOf(')') + 2).split(/\s+/)
  // rest[0] = state, rest[11] = utime, rest[12] = stime(内核文档 field 14/15)
  const ticks = Number(rest[11]) + Number(rest[12])
  const status = readRemote(`/proc/${pid}/status`)
  const rssKb = Number((status.match(/^VmRSS:\s+(\d+)/m) ?? [0, '0'])[1])
  return { ticks, rssKb }
}

const sleep = ms => new Promise(r => setTimeout(r, ms))

async function idle() {
  const first = sample()
  const t0 = Date.now()
  let maxRss = first.rssKb
  let sumRss = 0
  let n = 0
  const end = t0 + minutes * 60_000
  while (Date.now() < end) {
    await sleep(5000)
    const s = sample()
    maxRss = Math.max(maxRss, s.rssKb)
    sumRss += s.rssKb
    n += 1
  }
  const last = sample()
  const elapsed = (Date.now() - t0) / 1000
  const cpuPct = ((last.ticks - first.ticks) / CLK_TCK / elapsed) * 100
  return {
    minutes,
    rss_avg_mb: Number(((sumRss / Math.max(n, 1)) / 1024).toFixed(2)),
    rss_max_mb: Number((maxRss / 1024).toFixed(2)),
    cpu_pct: Number(cpuPct.toFixed(3)),
  }
}

async function rps(url) {
  if (!url) return null
  const first = sample()
  const t0 = Date.now()
  const end = t0 + seconds * 1000
  let ok = 0
  let failed = 0
  async function worker() {
    while (Date.now() < end) {
      try {
        const r = await fetch(url, { signal: AbortSignal.timeout(5000) })
        await r.arrayBuffer()
        if (r.ok) ok += 1
        else failed += 1
      } catch {
        failed += 1
      }
    }
  }
  await Promise.all(Array.from({ length: concurrency }, worker))
  const last = sample()
  const elapsed = (Date.now() - t0) / 1000
  const cpuPct = ((last.ticks - first.ticks) / CLK_TCK / elapsed) * 100
  return {
    url,
    seconds,
    concurrency,
    ok,
    failed,
    rps: Number((ok / elapsed).toFixed(1)),
    cpu_pct: Number(cpuPct.toFixed(3)),
  }
}

const idleReading = await idle()
const loadReading = await rps(loadUrl)
const nginxReading = await rps(nginxUrl)
const ratio =
  loadReading && nginxReading && nginxReading.rps > 0
    ? Number((loadReading.rps / nginxReading.rps).toFixed(2))
    : null

console.log(
  JSON.stringify(
    {
      host: ssh ?? 'local',
      pid: Number(pid),
      idle: idleReading,
      load: loadReading,
      nginx: nginxReading,
      gateway_vs_nginx_rps_ratio: ratio,
      budget: {
        idle_rss_mb_max: 10,
        idle_cpu_pct_max: 0.1,
        load_cpu_pct_max: 2,
        rps_ratio_min: 2,
      },
    },
    null,
    2,
  ),
)
