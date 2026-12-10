#!/usr/bin/env node
/**
 * cpu_gate.mjs — UNPENTPENTIUM_V1(WO-153 令①)业主 CPU 硬指标门禁。
 *
 * 业主令①逐字：「要求达到如 2C12GB 的服务器，**CPU 负载要求始终低于 0.2%**」。
 *
 * ## 口径（测量面必须先说清，否则「0.2%」不可判）
 *
 * * **对象** = 网关进程自身（不是整机）。整机读数会把别的进程算进来（本机与兄弟仓
 *   共享运行），那既不可复现也不是本项目的责任面。
 * * **Linux**：`/proc/<pid>/stat` 的 `utime+stime` 增量 ÷ 墙钟增量 ⇒ **单核百分比**
 *   （100% = 占满一核）。采样窗内取多次，报最大值与均值。
 * * **macOS**：`ps -o %cpu=`（系统提供的**衰减平均**，非区间精确值）⇒ 只用于
 *   阈值判定与趋势，不宣称与 Linux 逐位可比；本机开发机走这条。
 * * **状态** = 网关**就绪后的空载静息窗**（不跑业务）。业主令①的「始终低于
 *   0.2%」在业务负载下无意义（推理转发的 CPU 花在真实工作上），故本门禁钉
 *   「空载不得有后台自转」这一可判、可复现的面；业务面性能由
 *   `bench_usage`（P95）与 `singleflight_storm` 承担。
 *
 * ## 判据
 *
 *   ① 空载静息窗 CPU 峰值 ≤ `--max-percent`（缺省 0.2，业主指令值）。
 *   ② 采样下限自证：窗口内样本数 < 8 = 采样器空转 ⇒ 红（不伪装「零占用」）。
 *   ③ `--self-test`：对一个忙循环子进程采样，必须读数 > 50%（判定函数负控：
 *      采样器读不到真实占用 = 假绿，必须当场红）。
 *
 * 用法：
 *   node scripts/validation/cpu_gate.mjs [--binary <path>] [--max-percent 0.2]
 *        [--window-ms 60000] [--self-test]
 *
 * CI：**不**入 the public gate set（与 `memory_gate` 同档：需要真二进制，住 CI 独立 job
 * 与本地发布前复跑）。
 */
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync, spawn } from "node:child_process";

const argv = process.argv.slice(2);
const flag = (name) => argv.includes(name);
const optNum = (name, dflt) => {
  const i = argv.indexOf(name);
  return i >= 0 ? Number(argv[i + 1]) : dflt;
};
const optStr = (name) => {
  const i = argv.indexOf(name);
  return i >= 0 ? argv[i + 1] : undefined;
};

const MAX_PERCENT = optNum("--max-percent", 0.2);
const WINDOW_MS = optNum("--window-ms", 60_000);
const SAMPLE_MS = optNum("--sample-ms", 500);
const MIN_SAMPLES = 8;

function fail(msg) {
  console.error(`FAIL  ${msg}`);
  process.exit(1);
}

/** 进程累计 CPU 秒数（Linux = utime+stime/CLK_TCK；macOS = `ps -o time`）。 */
function cpuSeconds(pid) {
  const statPath = `/proc/${pid}/stat`;
  if (fs.existsSync(statPath)) {
    const raw = fs.readFileSync(statPath, "utf8");
    // comm 可能含空格与括号 ⇒ 从最后一个 ')' 之后开始切分。
    const fields = raw.slice(raw.lastIndexOf(")") + 2).split(" ");
    // 字段 14/15 = utime/stime（1-based 全表；此处切片后下标 11/12）。
    const utime = Number(fields[11]);
    const stime = Number(fields[12]);
    if (!Number.isFinite(utime) || !Number.isFinite(stime)) return null;
    // CLK_TCK 在 x86/aarch64 Linux 恒 100；用 getconf 校正一次。
    const hz = Number(
      execFileSync("getconf", ["CLK_TCK"], { encoding: "utf8" }).trim() || "100",
    );
    return (utime + stime) / (Number.isFinite(hz) && hz > 0 ? hz : 100);
  }
  // macOS：`ps -o time=` 形如 1:23.45 或 12:00.00（分:秒）；1 秒分辨率不足以判 0.2%
  // ⇒ 本平台改用 `%cpu`（衰减平均）作为判据，`cpuSeconds` 返回 null。
  return null;
}

/** 进程瞬时 CPU 百分比（单核口径）。 */
function cpuPercent(pid) {
  const ps = execFileSync("ps", ["-o", "%cpu=", "-p", String(pid)], { encoding: "utf8" });
  const v = Number(ps.trim());
  return Number.isFinite(v) ? v : null;
}

/** 采样窗内 CPU 占用峰值与均值（单核百分比）。 */
async function sampleWindow(pid, windowMs) {
  const useDelta = fs.existsSync(`/proc/${pid}/stat`);
  const started = Date.now();
  const deadline = started + windowMs;
  const samples = [];
  let prevCpu = useDelta ? cpuSeconds(pid) : null;
  let prevWall = Date.now();
  while (Date.now() < deadline) {
    await new Promise((r) => setTimeout(r, SAMPLE_MS));
    if (useDelta) {
      const cur = cpuSeconds(pid);
      const wall = Date.now();
      if (cur == null) continue;
      const pct = ((cur - prevCpu) / ((wall - prevWall) / 1000)) * 100;
      prevCpu = cur;
      prevWall = wall;
      if (Number.isFinite(pct) && pct >= 0) samples.push(pct);
    } else {
      const pct = cpuPercent(pid);
      if (pct != null) samples.push(pct);
    }
  }
  if (samples.length === 0) return { peak: null, avg: null, samples: 0 };
  const peak = Math.max(...samples);
  const avg = samples.reduce((a, b) => a + b, 0) / samples.length;
  return { peak, avg, samples: samples.length };
}

/** 负控：忙循环子进程必须被采到高占用（采样器读不到真值 = 假绿）。 */
async function selfTest() {
  const child = spawn(process.execPath, ["-e", "for(;;){}"], { stdio: "ignore" });
  try {
    await new Promise((r) => setTimeout(r, 300));
    const { peak, samples } = await sampleWindow(child.pid, 2500);
    if (samples < 2) fail("self-test: 采样器零/极少读数");
    if (!(peak > 50)) {
      fail(`self-test: 忙循环峰值仅 ${peak?.toFixed?.(1)}%（采样器读不到真实 CPU = 判据假绿）`);
    }
    console.log(
      `PASS  cpu_gate self-test(忙循环峰值 ${peak.toFixed(1)}% > 50% ⇒ 采样器有效;样本 ${samples})`,
    );
  } finally {
    try {
      child.kill("SIGKILL");
    } catch {}
  }
}

async function main() {
  const candidates = [
    optStr("--binary"),
    "target/release/hermes-router",
    "target/debug/hermes-router",
  ].filter(Boolean);
  const binary = candidates.find((p) => fs.existsSync(p));
  if (!binary) {
    fail(
      "找不到网关二进制(试 --binary <path>;缺省探测 target/release|debug/hermes-router)。" +
        "先 cargo build -p hermes-router-server(webui/dist 先行)。",
    );
  }

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "cpu-gate-"));
  const db = path.join(tmp, "gate.db");
  const port = 20000 + Math.floor(Math.random() * 20000);
  execFileSync(binary, ["migrate", "--db", db], { stdio: "inherit", env: process.env });

  const child = spawn(binary, ["--db", db, "--port", String(port), "--bind", "127.0.0.1"], {
    env: {
      ...process.env,
      JWT_SECRET: "c".repeat(64),
      DATABASE_URL: db,
      PORT: String(port),
      BIND_ADDR: "127.0.0.1",
      MIMALLOC_PURGE_DELAY: process.env.MIMALLOC_PURGE_DELAY ?? "0",
    },
    stdio: "ignore",
  });

  try {
    const deadline = Date.now() + 30_000;
    let ready = false;
    while (Date.now() < deadline) {
      if (child.exitCode !== null) fail("网关进程早退(先跑 migrate/启动日志排查)");
      try {
        const r = await fetch(`http://127.0.0.1:${port}/ready`);
        if (r.ok) {
          ready = true;
          break;
        }
      } catch {}
      await new Promise((r) => setTimeout(r, 250));
    }
    if (!ready) fail("网关 30s 未就绪(/ready 不通)");

    // 启动尾流(首次维护任务/连接池预热)不入空载窗。
    await new Promise((r) => setTimeout(r, 3000));
    const { peak, avg, samples } = await sampleWindow(child.pid, WINDOW_MS);
    if (samples < MIN_SAMPLES) {
      fail(`采样下限自证失败:窗口内仅 ${samples} 个样本(< ${MIN_SAMPLES})= 采样器空转`);
    }
    const fmt = (v) => `${v.toFixed(3)}%`;
    console.log(
      `  · 空载静息 CPU(单核口径):峰值 ${fmt(peak)} / 均值 ${fmt(avg)} · 样本 ${samples} · 窗 ${WINDOW_MS}ms`,
    );
    if (peak > MAX_PERCENT) {
      fail(
        `CPU 门禁:空载峰值 ${fmt(peak)} 超过 ${MAX_PERCENT}%(业主令①「始终低于 0.2%」;` +
          `先归因 = 后台任务自转 / 无界轮询 / 日志风暴,禁放宽阈值)`,
      );
    }
    console.log(`PASS  cpu_gate:空载 CPU 峰值 ${fmt(peak)} ≤ ${MAX_PERCENT}%(2C12GB 基准)`);
  } finally {
    try {
      child.kill();
    } catch {}
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

if (flag("--self-test")) {
  selfTest().then(
    () => process.exit(0),
    (e) => fail(e.message ?? String(e)),
  );
} else {
  main().catch((e) => fail(e.message ?? String(e)));
}
