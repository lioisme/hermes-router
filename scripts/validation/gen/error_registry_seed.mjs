#!/usr/bin/env node
/**
 * error_registry_seed.mjs — **出稿工具**(不是门禁):按 `lib/error_codes.mjs` 的
 * 代码面提取结果,生成 `rust/interface/api/migrations/088_*.sql` 的登记簿种子。
 *
 * 为什么要有它:200 枚码逐枚手抄 = 必然漂移;而「门禁自己生成产物」= 自己对账自己
 * (RS-02 明令禁止)。故分工是:
 *   · 本件 = **作者侧**一次性出稿(可重跑,产物入库接受评审);
 *   · `error_registry_parity.mjs` = **独立复核**(只读 rust/ 源码 ⇄ 已入库 SQL,两输入互证)。
 *
 * 主状态口径(确定性,可复核):状态集合含 `rust/interface/platform/src/error.rs`
 * 站点者取其值(平台错误构造单点最权威);否则取集合最小值。其余状态入 `http_status_alts`
 * —— **同码多状态本身是 V-010 同族的登记事实**,不隐藏、不合并。
 *
 * 用法:`node scripts/validation/gen/error_registry_seed.mjs [root] [--out <path>]`
 */
import fs from "node:fs";
import path from "node:path";
import { extractCodes, protectionCodes, errorSources } from "../lib/error_codes.mjs";

const root = path.resolve(process.argv[2] ?? ".");
const outIdx = process.argv.indexOf("--out");
const outRel =
  outIdx >= 0
    ? process.argv[outIdx + 1]
    : "rust/interface/api/migrations/088_hydrargyum_error_registry.sql";

/** 平台错误构造单点(主状态优先取自这里)。 */
const PLATFORM_ERROR = "rust/interface/platform/src/error.rs";

const codes = extractCodes(root);
const protection = protectionCodes(root);
const sources = errorSources(root);
if (sources.length !== 6) throw new Error(`ERROR_SOURCES 提取异常: ${sources.join(",")}`);

/** 逐码补一次「error.rs 站点状态」信息(主状态口径需要)。 */
function platformStatuses() {
  const text = fs.readFileSync(path.join(root, PLATFORM_ERROR), "utf8");
  const out = new Map();
  for (const m of text.matchAll(/\.with_code\(\s*"([a-z0-9_]+)"\s*\)/g)) {
    const ctx = text.slice(Math.max(0, m.index - 900), m.index);
    let best = null;
    for (const [n, v] of Object.entries({
      bad_request: 400, unauthorized: 401, payment_required: 402, forbidden: 403,
      not_found: 404, gone: 410, conflict: 409, payload_too_large: 413, unprocessable: 422,
      too_many_requests: 429, server: 500, internal_error: 500, bad_gateway: 502,
      service_unavailable: 503, gateway_timeout: 504,
    })) {
      const i = ctx.lastIndexOf(`::${n}(`);
      if (i >= 0 && (best === null || i > best.at)) best = { at: i, status: v };
    }
    for (const [n, v] of Object.entries({
      BAD_REQUEST: 400, UNAUTHORIZED: 401, PAYMENT_REQUIRED: 402, FORBIDDEN: 403,
      NOT_FOUND: 404, GONE: 410, CONFLICT: 409, TOO_MANY_REQUESTS: 429, INTERNAL_SERVER_ERROR: 500,
      BAD_GATEWAY: 502, SERVICE_UNAVAILABLE: 503, GATEWAY_TIMEOUT: 504,
    })) {
      const i = ctx.lastIndexOf(`StatusCode::${n}`);
      if (i >= 0 && (best === null || i > best.at)) best = { at: i, status: v };
    }
    if (best) out.set(m[1], best.status);
  }
  return out;
}
const fromPlatformError = platformStatuses();

const rows = [];
for (const [code, e] of [...codes].sort((a, b) => a[0].localeCompare(b[0]))) {
  const all = [...e.statuses].sort((a, b) => a - b);
  const dynamic = e.derivation.has("dynamic");
  if (all.length === 0 && !dynamic) {
    throw new Error(`码 ${code} 无状态可导出 —— 出稿前须人工定档(禁编造)`);
  }
  // 纯动态码(状态随上游应答,驱动侧 OAuth 面):`http_status` 记 NULL ——
  // 编一个固定值就是伪造事实;管理端按「动态」呈现。
  const primary =
    all.length === 0
      ? null
      : fromPlatformError.has(code)
        ? fromPlatformError.get(code)
        : all[0];
  const alts = primary === null ? [] : all.filter((s) => s !== primary);
  const derivation = [...e.derivation].sort().join("+");
  rows.push({
    code,
    primary,
    alts,
    sites: e.sites,
    derivation,
    protection: protection.has(code),
  });
}

const q = (s) => (s === null ? "NULL" : `'${String(s).replace(/'/g, "''")}'`);
const multi = rows.filter((r) => r.alts.length > 0);

const header = `-- 088_hydrargyum_error_registry.sql — HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-009/V-010/V-015):
-- 错误契约**登记簿**(码 → 状态 / 允许责任域集合 / 文案模板 / 上游透传位 / 保护性拒绝)。
--
-- 病灶:码以字符串字面量散布(非测试面 ${rows.reduce((a, r) => a + r.sites, 0)} 处 \`.with_code(…)\` /
-- **${rows.length} 枚 distinct 码**),生产码是开放集;台账实见 30 种码、可管文案仅 14 键
-- ⇒ 「所有错误类型可管理」无从判起(V-009/V-015)。
--
-- **种子是派生出来的,不是编造的**(可复核):
--   ① 状态:调用点邻域最近的 \`GatewayError::<ctor>(\` / \`StatusCode::<NAME>\`;
--      信封构造器函数(如 \`wire/openai.rs::err_server\`)体内的调用点,去**其调用点**取状态;
--   ② 主状态口径:状态集合含 \`rust/interface/platform/src/error.rs\` 站点者取其值
--      (平台错误构造单点最权威),否则取集合最小值;其余入 \`http_status_alts\`;
--      **状态随上游应答动态决定的码**(驱动侧 OAuth 面,\`status: <表达式>\` 形态)
--      记 \`http_status = NULL\` + \`derivation = 'dynamic'\` —— 编一个固定值就是伪造事实;
--   ③ 保护性拒绝位:取自 \`error.rs::PROTECTION_REJECTION_CODES\`(硬编码闭集搬进登记表);
--   ④ 允许责任域集合:出厂 = 六值全谱(与现行为等值,零行为变化;管理员可收窄,
--      收窄后越界组合由 \`error_registry_parity\` + 运行期校验报出 —— AC-16);
--   ⑤ \`message_template\` 出厂 NULL = 沿用既有渲染轨(不新造 170 条文案);
--   ⑥ \`passthrough_upstream\` 出厂 1 = 现行为(上游原文随信封透传)。
--
-- 唯一事实源边界:本表**不存主责域**——主责域的唯一事实源是
-- \`GatewayError::error_source()\`(逐实例判定);本表只存**允许出现的域集合**,
-- 两者职责不同、不得互相顶替(避免同一事实两处住址)。
--
-- 复核 = \`node scripts/validation/error_registry_parity.mjs .\`(只读 rust/ 源码 ⇄ 本文件,两输入互证)。
-- 出稿 = \`node scripts/validation/gen/error_registry_seed.mjs .\`(作者侧工具,不是门禁)。
--
-- 登记事实(不隐藏):**${multi.length} 枚码同码多状态**(V-010 同族 —— 一个稳定码承载两种状态语义),
-- 其 \`http_status_alts\` 非空即为证据:
${multi.map((r) => `--   · ${r.code}: 主 ${r.primary},另见 ${r.alts.join("/")}`).join("\n")}

CREATE TABLE IF NOT EXISTS error_registry (
    -- 稳定码(闭集;PK)
    code                 TEXT PRIMARY KEY,
    -- 主状态(口径见文件头②);**NULL = 状态随上游应答动态决定**(与 derivation 含 dynamic 配套)
    http_status          INTEGER
                         CHECK (http_status IS NULL OR http_status BETWEEN 100 AND 599),
    -- 同码其它状态(逗号分隔;NULL = 单状态。非空即 V-010 同族登记事实)
    http_status_alts     TEXT,
    -- 允许责任域集合(逗号分隔;闭集 = error.rs::ERROR_SOURCES)
    allowed_sources      TEXT NOT NULL,
    -- 文案模板(NULL = 沿用既有渲染轨;非空 = 覆盖)
    message_template     TEXT,
    -- 是否原样透传上游信封(1 = 现行为)
    passthrough_upstream INTEGER NOT NULL DEFAULT 1,
    -- 保护性拒绝(平台自保生效,非平台故障;替 error.rs 的硬编码闭集)
    is_protection        INTEGER NOT NULL DEFAULT 0,
    is_active            INTEGER NOT NULL DEFAULT 1,
    -- 派生来源(可复核的痕迹:ctor / status_code / helper / none)
    derivation           TEXT NOT NULL,
    -- 调用点计数(观测面;不参与判定)
    sites                INTEGER NOT NULL DEFAULT 0,
    created_at           INTEGER NOT NULL,
    -- 不变量:主状态为 NULL ⟺ 该码是动态码(禁止「无状态又非动态」的行)
    CHECK (http_status IS NOT NULL OR derivation LIKE '%dynamic%')
);

`;

const values = rows
  .map(
    (r) =>
      `    (${q(r.code)}, ${r.primary === null ? "NULL" : r.primary}, ${r.alts.length ? q(r.alts.join(",")) : "NULL"}, ` +
      `${q(sources.join(","))}, NULL, 1, ${r.protection ? 1 : 0}, 1, ${q(r.derivation)}, ${r.sites}, ` +
      `CAST(strftime('%s','now') AS INTEGER))`,
  )
  .join(",\n");

const tail = `\nON CONFLICT(code) DO NOTHING;

-- ── 终检:码面覆盖必须等于出稿时的码数(漏行 = 本迁移缺陷,强制失败)──────
CREATE TEMP TABLE _tmp_error_registry_guard (ok INTEGER NOT NULL CHECK (ok = 1));
INSERT INTO _tmp_error_registry_guard (ok)
SELECT (SELECT COUNT(*) FROM error_registry) = ${rows.length};
DROP TABLE _tmp_error_registry_guard;
`;

const sql =
  header +
  `INSERT INTO error_registry
    (code, http_status, http_status_alts, allowed_sources, message_template,
     passthrough_upstream, is_protection, is_active, derivation, sites, created_at)
VALUES\n` +
  values +
  tail;

const out = path.join(root, outRel);
fs.writeFileSync(out, sql);
console.log(
  `出稿完成:${outRel} · ${rows.length} 枚码 · 同码多状态 ${multi.length} 枚 · ` +
    `保护性拒绝 ${rows.filter((r) => r.protection).length} 枚 · 允许域集合 ${sources.length} 值`,
);
