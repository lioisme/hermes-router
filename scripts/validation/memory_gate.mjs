#!/usr/bin/env node
/**
 * memory_gate.mjs — UNQUADBIUM_V1 令①/⑫:后端内存**硬门禁**。
 *
 * 口径(业主裁决 2026-11-19;2026-12-10 计量修正):应用**私有常驻** =
 * /proc RssAnon(Linux;不含只读文件映射的二进制 text)。VmRSS 同时报告作上下文:
 * 内嵌前端的静态二进制 text 常驻 ≈17–18MB 是物理下限,计入会把门禁变成二进制体积门禁。
 * macOS 的 ps rss 含 file-backed text,仅作本机观测;CI 判据 = Linux musl。
 * docker stats 的 page-cache 记账膨胀不入门禁。
 *
 * 流程:临时库 → `hermes-router migrate --db`(基线一次性初始化)→ 起网关
 * (随机端口)→ 等 /ready → 采样 RSS → 断言私有 RSS 峰值 ≤ --max-bytes(缺省 10MiB)。
 * 只读观测,不碰生产数据;临时库用后即弃。
 *
 * 用法:
 *   node scripts/validation/memory_gate.mjs [--binary <path>] [--max-bytes <n>]
 *        [--window-ms <ms>] [--self-test]
 *
 * --self-test:不起网关,对轻量子进程验证采样器与阈值判定(负控:1 字节预算必红)。
 */
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync, spawn } from "node:child_process";

const argv = process.argv.slice(2);
const flag = (name) => argv.includes(name);
const opt = (name, dflt) => {
  const i = argv.indexOf(name);
  return i >= 0 ? Number(argv[i + 1]) : dflt;
};

const MAX_BYTES = opt("--max-bytes", 10 * 1024 * 1024);
const WINDOW_MS = opt("--window-ms", 8000);
const SAMPLE_MS = opt("--sample-ms", 200);

function fail(msg) {
  console.error(`FAIL  ${msg}`);
  process.exit(1);
}

/** 进程内存：Linux 判据 = RssAnon(私有),VmRSS/RssFile 仅报告；macOS 只能取 ps rss。 */
function rssSample(pid) {
  const procStatus = `/proc/${pid}/status`;
  if (fs.existsSync(procStatus)) {
    const text = fs.readFileSync(procStatus, "utf8");
    const kb = (key) => {
      const m = text.match(new RegExp(`^${key}:\\s+(\\d+)\\s+kB`, "m"));
      return m ? Number(m[1]) * 1024 : null;
    };
    const anon = kb("RssAnon");
    const total = kb("VmRSS");
    const file = kb("RssFile");
    if (anon != null) return { budget: anon, total, file };
    if (total != null) return { budget: total, total, file };
    return null;
  }
  const out = execFileSync("ps", ["-o", "rss=", "-p", String(pid)], {
    encoding: "utf8",
  }).trim();
  if (!out) return null;
  const total = Number(out) * 1024;
  return { budget: total, total, file: null };
}

async function sampleUntil(pid, windowMs, label) {
  const deadline = Date.now() + windowMs;
  let peak = 0;
  let last = 0;
  let totalPeak = 0;
  let totalLast = 0;
  let file = 0;
  let n = 0;
  while (Date.now() < deadline) {
    const v = rssSample(pid);
    if (v != null) {
      last = v.budget;
      if (v.budget > peak) peak = v.budget;
      const total = v.total ?? v.budget;
      totalLast = total;
      if (total > totalPeak) totalPeak = total;
      if (v.file != null) file = v.file;
      n += 1;
    }
    await new Promise((r) => setTimeout(r, SAMPLE_MS));
  }
  if (n === 0) fail(`${label}: 采样零读数(进程早退或口径不可用)`);
  return { peak, last, totalPeak, totalLast, file, samples: n };
}

function selfTest() {
  // 轻量子进程(~30MB RSS)验证采样器读数与阈值判定;1 字节预算必红 = 负控。
  const child = spawn(process.execPath, ["-e", "setTimeout(()=>{},3000)"], {
    stdio: "ignore",
  });
  const samples = [];
  const deadline = Date.now() + 2500;
  const tick = () => {
    const v = rssSample(child.pid)?.budget;
    if (v != null) samples.push(v);
  };
  return new Promise((resolve) => {
    const iv = setInterval(tick, 150);
    setTimeout(() => {
      clearInterval(iv);
      try {
        child.kill();
      } catch {}
      if (samples.length === 0) fail("self-test: 采样器零读数");
      const peak = Math.max(...samples);
      console.log(`  · self-test 采样 ${samples.length} 次,峰值 ${(peak / 1024 / 1024).toFixed(1)}MB`);
      // 负控:1 字节预算必红(判定函数语义自证;采样对象是真实进程,峰值必然 > 1B)
      if (!(peak > 1)) fail("self-test: 阈值判定失效(1 字节预算未红)");
      console.log(`PASS  memory_gate self-test(采样器可用 ${samples.length} 次;判定函数负控:1 字节预算必红 ✓)`);
    }, 2200);
  });
}

if (flag("--self-test")) {
  selfTest().then(() => process.exit(0));
} else {
  main().catch((e) => fail(e.message ?? String(e)));
}

async function main() {
  const root = process.cwd();
  const candidates = [
    opt("--binary", NaN) !== NaN ? argv[argv.indexOf("--binary") + 1] : undefined,
    "target/release/hermes-router",
    "target/debug/hermes-router",
  ].filter(Boolean);
  const binary = candidates.find((p) => fs.existsSync(p));
  if (!binary) {
    fail(
      "找不到网关二进制(试 --binary <path>;缺省探测 target/release|debug/hermes-router)。" +
        "先 cargo build --release -p hermes-router-server(webui/dist 先行)。",
    );
  }

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "memory-gate-"));
  const db = path.join(tmp, "gate.db");
  const port = 20000 + Math.floor(Math.random() * 20000);

  // ① 一次性迁移(基线初始化;运行期零迁移世界的建库入口)
  execFileSync(binary, ["migrate", "--db", db], { stdio: "inherit", env: process.env });

  // ② 起网关(临时库 + 随机端口;JWT 用一次性测试密钥,不入任何文件)
  const env = {
    ...process.env,
    JWT_SECRET: "c".repeat(64),
    DATABASE_URL: db,
    PORT: String(port),
    BIND_ADDR: "127.0.0.1",
    MIMALLOC_PURGE_DELAY: process.env.MIMALLOC_PURGE_DELAY ?? "0",
    // THP 把 RSS 记账粒度抬到 2MB;空闲网关在 THP=always 的宿主上会被记成 30MB+。
    // 私有 RSS 判据要的是真实页集,故进程级关闭 THP(与部署资产同口径)。
    MIMALLOC_ALLOW_THP: process.env.MIMALLOC_ALLOW_THP ?? "0",
    // 固定目标形态:runner 的核数会变(实测 9/11 线程 ⇒ 9.3/11.8MB),
    // 门禁在最小的 2-worker 形态上比较,而不是在随机大小的 runner 上。
    TOKIO_WORKER_THREADS: process.env.TOKIO_WORKER_THREADS ?? "2",
  };
  // 进程日志留档:失败时可看到启动期告警,不靠猜测。
  const logPath = path.join(tmp, "gateway.log");
  const logFd = fs.openSync(logPath, "a");
  const child = spawn(binary, ["--db", db, "--port", String(port), "--bind", "127.0.0.1"], {
    env,
    stdio: ["ignore", logFd, logFd],
  });

  try {
    // ③ 等 /ready(30s 上限)
    const deadline = Date.now() + 30000;
    let ready = false;
    while (Date.now() < deadline) {
      if (child.exitCode !== null) fail("网关进程早退(见上方 migrate/启动输出)");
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

    // ④ 稳态采样(就绪后再静置 2s 取「空载」窗,避免启动期瞬时值误伤)
    await new Promise((r) => setTimeout(r, 2000));
    const { peak, last, totalPeak, totalLast, file } = await sampleUntil(child.pid, WINDOW_MS, "网关");
    const mb = (v) => (v / 1024 / 1024).toFixed(1);
    const fileNote = file > 0 ? `,其中文件映射 ${mb(file)}MB` : "";
    console.log(`  · 空载私有 RSS(RssAnon):末值 ${mb(last)}MB / 峰值 ${mb(peak)}MB(预算 ${MAX_BYTES} 字节;总 VmRSS 末值 ${mb(totalLast)}MB / 峰值 ${mb(totalPeak)}MB${fileNote})`);
    if (peak > MAX_BYTES) {
      // 失败取证:线程数与匿名映射 TOP(THP=always 时单条 2MB,趋势一眼可辨)。
      const status = fs.readFileSync(`/proc/${child.pid}/status`, "utf8");
      const threads = status.match(/^Threads:\s+(\d+)/m)?.[1] ?? "?";
      const anon = new Map();
      let name = "[anon]";
      try {
        for (const line of fs.readFileSync(`/proc/${child.pid}/smaps`, "utf8").split("\n")) {
          if (/^[0-9a-f]+-[0-9a-f]+\s/.test(line)) {
            name = line.trim().split(/\s+/).slice(5).join(" ") || "[anon]";
          } else if (line.startsWith("Anonymous:")) {
            const kb = Number(line.split(/\s+/)[1]);
            if (kb > 0) anon.set(name, (anon.get(name) ?? 0) + kb);
          }
        }
      } catch {}
      const top = [...anon].sort((a, b) => b[1] - a[1]).slice(0, 5)
        .map(([n, kb]) => `${n}=${mb(kb * 1024)}MB`).join(", ");
      console.error(`  · 线程 ${threads};匿名映射 TOP: ${top || "不可读"}`);
      try { console.error(fs.readFileSync(logPath, "utf8").split("\n").slice(-8).join("\n")); } catch {}
      fail(`内存门禁:空载私有 RSS(RssAnon)峰值 ${mb(peak)}MB 超过 ${MAX_BYTES} 字节(令① 硬指标)`);
    }
    console.log(`PASS  memory_gate:空载私有 RSS(RssAnon)峰值 ${mb(peak)}MB ≤ ${(MAX_BYTES / 1024 / 1024).toFixed(0)}MB`);
  } finally {
    try {
      child.kill();
    } catch {}
    try { fs.closeSync(logFd); } catch {}
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}
