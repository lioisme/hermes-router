#!/usr/bin/env node
/**
 * error_registry_parity.mjs — HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-009/V-010/V-015):
 * **错误契约登记簿与代码事实的同源对账**(AC-13 / AC-14 / AC-16 半区)。
 *
 * 为什么不是「从代码生成登记簿」:那样臂恒绿(自己对账自己 = 本仓反复登记的自我实现
 * 门禁)。本件让**两个独立输入**互证:
 *   ① 代码事实 = `rust/` 非测试面 `.with_code("…")` / `.with_code(CONST)` /
 *      `code: Some("…")` 三形态(经 `lib/error_codes.mjs` 提取,含状态与派生来源);
 *   ② 登记事实 = 已入库的迁移 SQL(`rust/interface/api/migrations/088_*.sql`)。
 *
 * 判据(任一破即红):
 *   · **覆盖**:代码面每个码在登记簿必有行(AC-13:禁「代码有、登记无」);
 *   · **无孤儿**:登记簿每行必须仍对应代码面的码(码删了行不删 = 死行);
 *   · **状态等值**:`{http_status} ∪ http_status_alts` == 代码面观测到的静态状态集合
 *     (纯动态码 ⇒ 两侧都必须为空 / NULL);
 *   · **派生痕迹**:`derivation` 必须与代码面观测到的派生来源集合一致(可复核);
 *   · **保护位**:`is_protection` 必须与 `error.rs::PROTECTION_REJECTION_CODES` 逐码一致;
 *   · **允许域集合**:非空 ∧ ⊆ `error.rs::ERROR_SOURCES` 六值闭集(AC-16 的配置域校验);
 *   · **多状态登记**:`http_status_alts` 非空 ⟺ 观测到多状态(V-010 同族不得隐藏)。
 *
 * 可选:`--db <path>` 时追加 AC-14 —— 生产台账实见码必须全部有登记行
 * (查 `call_logs.error_code` 的 distinct;只读打开)。
 *
 * 用法:`node scripts/validation/error_registry_parity.mjs [root] [--db <path>]`
 */
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { extractCodes, protectionCodes, errorSources } from "./lib/error_codes.mjs";

const require = createRequire(import.meta.url);
const argv = process.argv.slice(2);
const root = path.resolve(argv.find((a) => !a.startsWith("--")) ?? ".");
const dbIdx = argv.indexOf("--db");
const dbPath = dbIdx >= 0 ? argv[dbIdx + 1] : undefined;

const REGISTRY_SQLS = [
  // CURIUM_V1 D7(CU-15):登记簿唯一声明面(启动期全量重建;历史 088…122 迁移
  // 保留为已应用史,不再是 parity 输入 —— 双独立输入互证纪律不变:代码抽取 ⇄ 本文件)
  "rust/interface/api/src/db/error_registry_seed.sql",
];

// ── ① 代码事实 ─────────────────────────────────────────────────────────────
const codes = extractCodes(root);
const protection = protectionCodes(root);
const sources = errorSources(root);
if (sources.length !== 6) {
  console.log(`FAIL  主责域闭集提取失败(期望 6 值,实得 ${sources.length})`);
  process.exit(1);
}

// ── ② 登记事实(解析已入库 SQL;不调用出稿工具)──────────────────────────────
const sql = REGISTRY_SQLS.map((rel) => fs.readFileSync(path.join(root, rel), "utf8")).join("\n");
const rowRe =
  /^\s*\('([a-z0-9_]+)',\s*(NULL|\d+),\s*(NULL|'[^']*'),\s*'([^']*)',\s*(NULL|'[^']*'),\s*(\d+),\s*(\d+),\s*(\d+),\s*'([^']*)',\s*(\d+),/gm;
const registry = new Map();
/** 按语句序处理:DELETE(退役码)后再 INSERT(同名重登记 = 状态修订)。 */
for (const stmt of sql.split(";")) {
  if (/DELETE\s+FROM\s+error_registry/i.test(stmt)) {
    if (/WHERE\s+code\s*=\s*'[a-z0-9_]+'/i.test(stmt)) {
      const m = stmt.match(/WHERE\s+code\s*=\s*'([a-z0-9_]+)'/i);
      if (m) registry.delete(m[1]);
    } else {
      for (const m of stmt.matchAll(/'([a-z0-9_]+)'/g)) registry.delete(m[1]);
    }
    continue;
  }
  if (!/INSERT\s+(OR\s+IGNORE\s+)?INTO\s+error_registry/i.test(stmt)) continue;
  for (const m of stmt.matchAll(rowRe)) {
    registry.set(m[1], {
    code: m[1],
    status: m[2] === "NULL" ? null : Number(m[2]),
    alts: m[3] === "NULL" ? [] : m[3].replace(/'/g, "").split(",").filter(Boolean).map(Number),
    allowedSources: m[4].split(",").filter(Boolean),
    messageTemplate: m[5],
    passthrough: Number(m[6]),
    protection: Number(m[7]) === 1,
    active: Number(m[8]) === 1,
    derivation: m[9],
    sites: Number(m[10]),
    });
  }
}
if (registry.size < 50) {
  console.log(
    `FAIL  登记簿解析面失效(仅解析到 ${registry.size} 行)—— 解析器与 SQL 形态脱节,禁止以此判「零缺口」`,
  );
  process.exit(1);
}

const failures = [];
const notes = [];

// ── 判据 1/2:覆盖与孤儿 ────────────────────────────────────────────────────
const missing = [...codes.keys()].filter((c) => !registry.has(c)).sort();
if (missing.length) {
  failures.push(`代码面有、登记簿无(${missing.length} 枚):${missing.slice(0, 12).join(", ")}`);
}
const orphans = [...registry.keys()].filter((c) => !codes.has(c)).sort();
if (orphans.length) {
  failures.push(`登记簿有、代码面无(死行 ${orphans.length} 枚):${orphans.slice(0, 12).join(", ")}`);
}

// ── 判据 3/4/5/6/7:逐码字段等值 ────────────────────────────────────────────
let checked = 0;
for (const [code, e] of codes) {
  const r = registry.get(code);
  if (!r) continue;
  checked += 1;
  const observed = [...e.statuses].sort((a, b) => a - b);
  const declared = [...(r.status === null ? [] : [r.status]), ...r.alts].sort((a, b) => a - b);
  if (JSON.stringify(observed) !== JSON.stringify(declared)) {
    failures.push(
      `${code}: 状态不等值(代码面 [${observed}] ⇄ 登记 [${declared}])`,
    );
  }
  const dyn = e.derivation.has("dynamic");
  const stream = e.derivation.has("stream");
  if (observed.length === 0 && !dyn && !stream) {
    failures.push(`${code}: 代码面无静态状态且非动态/流内码 ⇒ 登记值无据(禁编造)`);
  }
  if (stream !== r.derivation.split('+').includes('stream')) {
    failures.push(`${code}: 流内错误派生与登记不一致`);
  }
  if (dyn && !r.derivation.includes("dynamic")) {
    failures.push(`${code}: 代码面存在动态状态站点,登记 derivation 未记 dynamic`);
  }
  if (!dyn && r.derivation.includes("dynamic")) {
    failures.push(`${code}: 登记 derivation 声称 dynamic,代码面无动态站点`);
  }
  if (r.alts.length > 0 !== observed.length > 1) {
    failures.push(`${code}: http_status_alts 非空 ⟺ 多状态 判据破(alt=${r.alts})`);
  }
  if (r.allowedSources.length === 0 || r.allowedSources.some((s) => !sources.includes(s))) {
    failures.push(`${code}: allowed_sources 越出六值闭集(${r.allowedSources.join(",")})`);
  }
  if (r.protection !== protection.has(code)) {
    failures.push(
      `${code}: is_protection 与 PROTECTION_REJECTION_CODES 不一致(登记 ${r.protection})`,
    );
  }
  if (r.passthrough !== 0 && r.passthrough !== 1) {
    failures.push(`${code}: passthrough_upstream 非布尔(${r.passthrough})`);
  }
}

// ── 可选:AC-14 生产台账实见码 ─────────────────────────────────────────────
if (dbPath) {
  if (!fs.existsSync(dbPath)) {
    failures.push(`--db 指向的库不存在:${dbPath}`);
  } else {
    const { DatabaseSync } = require("node:sqlite");
    const conn = new DatabaseSync(`file:${dbPath}?mode=ro`, { readOnly: true });
    try {
      const rows = conn
        .prepare(
          "SELECT DISTINCT error_code AS c FROM call_logs WHERE error_code IS NOT NULL AND error_code <> ''",
        )
        .all();
      const seen = rows.map((r) => r.c);
      const unregistered = seen.filter((c) => !registry.has(c)).sort();
      notes.push(`台账实见码 ${seen.length} 枚(distinct)`);
      if (unregistered.length) {
        failures.push(
          `生产台账实见但未登记(${unregistered.length} 枚):${unregistered.slice(0, 12).join(", ")}`,
        );
      }
    } catch (err) {
      notes.push(`台账查询跳过:${err.message}`);
    } finally {
      conn.close();
    }
  }
} else {
  notes.push("未给 --db:跳过 AC-14 生产台账覆盖核对");
}

for (const n of notes) console.log(`  · ${n}`);
console.log(
  `  · 代码面 ${codes.size} 枚码 / ${[...codes.values()].reduce((a, e) => a + e.sites, 0)} 调用点 · ` +
    `登记簿 ${registry.size} 行 · 逐码字段对账 ${checked} 枚 · 动态码 ` +
    `${[...codes.values()].filter((e) => e.derivation.has("dynamic")).length} 枚 · ` +
    `保护性拒绝 ${protection.size} 枚`,
);
if (failures.length) {
  console.log(`FAIL  错误契约登记簿与代码事实不同源(${failures.length} 条):`);
  for (const f of failures) console.log(`      - ${f}`);
  process.exit(1);
}
console.log("PASS  登记簿 ⇄ 代码事实同源(覆盖 / 无孤儿 / 状态等值 / 派生痕迹 / 保护位 / 允许域闭集)");
