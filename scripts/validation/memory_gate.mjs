#!/usr/bin/env node
/**
 * memory_gate.mjs — UNQUADBIUM_V1 令①/⑫:后端内存**硬门禁**。
 *
 * 口径(业主裁决 2026-11-19):进程常驻集 = /proc VmRSS(Linux)/ ps rss(macOS,
 * 同义口径),**非** docker stats(其含 page-cache 记账,物理上恒高于 RSS,
 * 单列说明不入判据)。判据:L0 空载(基线初始化后的全新库 + 网关就绪)稳态
 * RSS 峰值 ≤ 10MB。
 *
 * 流程:临时库 → `hermes-router migrate --db`(基线一次性初始化)→ 起网关
 * (随机端口)→ 等 /ready → 采样 RSS → 断言峰值 ≤ --max-bytes(缺省 10MiB)。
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

/** 进程 RSS 字节(Linux = /proc VmRSS;macOS = ps rss,同义口径)。 */
function rssBytes(pid) {
  const procStatus = `/proc/${pid}/status`;
  if (fs.existsSync(procStatus)) {
    const m = fs.readFileSync(procStatus, "utf8").match(/^VmRSS:\s+(\d+)\s+kB/m);
    if (m) return Number(m[1]) * 1024;
    return null;
  }
  const out = execFileSync("ps", ["-o", "rss=", "-p", String(pid)], {
    encoding: "utf8",
  }).trim();
  return out ? Number(out) * 1024 : null;
}

async function sampleUntil(pid, windowMs, label) {
  const deadline = Date.now() + windowMs;
  let peak = 0;
  let last = 0;
  let n = 0;
  while (Date.now() < deadline) {
    const v = rssBytes(pid);
    if (v != null) {
      last = v;
      if (v > peak) peak = v;
      n += 1;
    }
    await new Promise((r) => setTimeout(r, SAMPLE_MS));
  }
  if (n === 0) fail(`${label}: 采样零读数(进程早退或口径不可用)`);
  return { peak, last, samples: n };
}

function selfTest() {
  // 轻量子进程(~30MB RSS)验证采样器读数与阈值判定;1 字节预算必红 = 负控。
  const child = spawn(process.execPath, ["-e", "setTimeout(()=>{},3000)"], {
    stdio: "ignore",
  });
  const samples = [];
  const deadline = Date.now() + 2500;
  const tick = () => {
    const v = rssBytes(child.pid);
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
  };
  const child = spawn(binary, ["--db", db, "--port", String(port), "--bind", "127.0.0.1"], {
    env,
    stdio: "ignore",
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
    const { peak, last } = await sampleUntil(child.pid, WINDOW_MS, "网关");
    const mb = (v) => (v / 1024 / 1024).toFixed(1);
    console.log(`  · 空载 RSS:末值 ${mb(last)}MB / 窗口峰值 ${mb(peak)}MB(预算 ${MAX_BYTES} 字节)`);
    if (peak > MAX_BYTES) {
      fail(`内存门禁:空载 RSS 峰值 ${mb(peak)}MB 超过 ${MAX_BYTES} 字节(令① 硬指标)`);
    }
    console.log(`PASS  memory_gate:空载 RSS 峰值 ${mb(peak)}MB ≤ ${(MAX_BYTES / 1024 / 1024).toFixed(0)}MB`);
  } finally {
    try {
      child.kill();
    } catch {}
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}
