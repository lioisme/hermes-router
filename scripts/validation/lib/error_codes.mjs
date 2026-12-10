/**
 * error_codes.mjs — 稳定错误码的**代码面提取器**(HYDRARGYUM_V1 D6)。
 *
 * 唯一职责:从 `rust/` 非测试面源码里,把「`.with_code("…")` 调用点」归约成
 * `码 → { 状态集合, 调用点数, 派生来源 }`。它**不读**迁移/文档,也不写任何产物
 * —— 于是「码的事实」与「登记簿的事实」是两个独立输入(RS-02 同律:禁自己对账自己)。
 *
 * 状态来源三档(逐档收窄,全部可在源码复核):
 *   ① `site`   :调用点邻域最近的 `GatewayError::<ctor>(` / `StatusCode::<NAME>`;
 *   ② `helper` :调用点在一个**信封构造器函数**体内(如 `wire/openai.rs::err_server`),
 *                则去该函数的**调用点**取状态(如 `GatewayError::new(StatusCode::X, err_server())`);
 *   ③ `none`   :两档都拿不到 ⇒ 如实记 `none`(登记簿据此判「未登记/待人工定档」)。
 *
 * 用法:`import { extractCodes } from './lib/error_codes.mjs'`
 */
import fs from "node:fs";
import path from "node:path";
import { resolveSources, sourceScanPaths } from "../driver_sources.mjs";

/** 便捷构造器 → HTTP 状态(`GatewayError::<name>(`)。 */
const CTOR_STATUS = {
  bad_request: 400,
  unauthorized: 401,
  payment_required: 402,
  forbidden: 403,
  not_found: 404,
  conflict: 409,
  payload_too_large: 413,
  unprocessable: 422,
  too_many_requests: 429,
  server: 500,
  internal_error: 500,
  bad_gateway: 502,
  service_unavailable: 503,
  gateway_timeout: 504,
};

/** `StatusCode::<NAME>` → 状态(显式构造形态)。 */
const STATUS_CODE = {
  OK: 200,
  BAD_REQUEST: 400,
  UNAUTHORIZED: 401,
  PAYMENT_REQUIRED: 402,
  FORBIDDEN: 403,
  NOT_FOUND: 404,
  GONE: 410,
  CONFLICT: 409,
  PAYLOAD_TOO_LARGE: 413,
  UNPROCESSABLE_ENTITY: 422,
  TOO_MANY_REQUESTS: 429,
  INTERNAL_SERVER_ERROR: 500,
  NOT_IMPLEMENTED: 501,
  BAD_GATEWAY: 502,
  SERVICE_UNAVAILABLE: 503,
  GATEWAY_TIMEOUT: 504,
};

/**
 * 码的三条出现形态(全部覆盖,否则「200 枚」是低估):
 *   ① `\\.with_code("literal")`  —— 主形态;
 *   ② `\\.with_code(CONST)`       —— 常量传递(如 `ERROR_CODE_RATE_LIMIT_EXCEEDED`);
 *   ③ `code: Some("literal")`     —— 结构体字面量赋值(驱动 OAuth 面 / 平台自产码)。
 */
const CODE_CALL =
  /\.with_code\(\s*"([a-z0-9_]+)"\s*\)|\.with_code\(\s*([A-Z][A-Z0-9_]*)\s*\)|(?<![_a-zA-Z])code:\s*Some\(\s*"([a-z0-9_]+)"|(?<![_a-zA-Z])code:\s*Some\(\s*([A-Z][A-Z0-9_]*)/g;
/** 视窗:调用点之前这么多字符内找状态信号(表达式级;跨语句即视为无信号)。 */
const LOOKBACK = 900;

function rustSources(root) {
  const out = [];
  const walk = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) {
        if (e.name === "target" || e.name === "node_modules") continue;
        walk(p);
      } else if (e.name.endsWith(".rs")) {
        const rel = path.relative(root, p).split(path.sep).join("/");
        // 测试面排除(判据件里的字面量不是对外契约)
        if (rel.includes("/tests/") || rel.endsWith("_test.rs")) continue;
        out.push({ rel, text: fs.readFileSync(p, "utf8") });
      }
    }
  };
  for (const dir of sourceScanPaths(resolveSources(root), "rust")) walk(dir);
  return out;
}

/**
 * **声明面**:`pub const X: [(&str, u16); N] = [(NAME_OR_LITERAL, STATUS), …];`
 *
 * 用途 = 动态码(源码里没有 `.with_code("…")` 字面量,如 `db_error_code()` 的三档)
 * 的显式登记位。返回 码 → 状态。
 */
export function declaredCodes(root) {
  const out = new Map();
  for (const { text } of rustSources(root)) {
    for (const m of text.matchAll(
      /pub const [A-Z][A-Z0-9_]*:\s*\[&?\(?\s*&str\s*,?\s*u16\s*\)?;\s*\d+\]\s*=\s*\[([\s\S]*?)\];/g,
    )) {
      for (const e of m[1].matchAll(/\(\s*(?:"([a-z0-9_]+)"|([A-Z][A-Z0-9_]*))\s*,\s*(\d{3})\s*\)/g)) {
        const code = e[1] ?? constMapOf(root).get(e[2]);
        if (code) out.set(code, Number(e[3]));
      }
    }
  }
  return out;
}

let _constCache = null;
function constMapOf(root) {
  if (_constCache === null) _constCache = constCodes(root);
  return _constCache;
}

/** `pub const X: &str = "…";` 全局常量表(形态②的解析源;同一事实不手抄)。 */
function constCodes(root) {
  const map = new Map();
  for (const { text } of rustSources(root)) {
    for (const m of text.matchAll(/pub const ([A-Z][A-Z0-9_]*):\s*&str\s*=\s*"([a-z0-9_]+)"/g)) {
      map.set(m[1], m[2]);
    }
  }
  return map;
}

/** 视窗内最近的状态信号(构造器优先于 StatusCode,取位置更靠后者)。 */
function statusIn(ctx) {
  let best = null;
  for (const [name, status] of Object.entries(CTOR_STATUS)) {
    const i = ctx.lastIndexOf(`::${name}(`);
    if (i >= 0 && (best === null || i > best.at)) best = { at: i, status, how: "ctor" };
  }
  for (const [name, status] of Object.entries(STATUS_CODE)) {
    const i = ctx.lastIndexOf(`StatusCode::${name}`);
    if (i >= 0 && (best === null || i > best.at)) best = { at: i, status, how: "status_code" };
  }
  // 结构体字面量形态:`DriverError::Upstream { status: 400, …, code: Some("…") }`
  // 引号前导排除(`json!({ "status": 409 })` 不是错误状态,是载荷字段)。
  for (const m of ctx.matchAll(/(?<!["_a-zA-Z])status:\s*(\d{3})\b/g)) {
    if (best === null || m.index > best.at) best = { at: m.index, status: Number(m[1]), how: "field" };
  }
  // **动态**形态:`status,`(字段简写)或 `status: <表达式>`(非三位数字)—— 值来自
  // 上游应答/局部变量,编译期不可知。诚实记 `dynamic`,不编一个固定状态
  // (驱动侧 OAuth 面即此形)。引号前导排除,`"status": 200` 是载荷字段不是错误状态。
  for (const m of ctx.matchAll(/(?<!["_a-zA-Z])status:\s*([^,}\n]+)/g)) {
    if (/^\d{3}$/.test(m[1].trim())) continue; // 静态数字形态(已由上面 field 规则收)
    if (best === null || m.index > best.at) best = { at: m.index, status: null, how: "dynamic" };
  }
  for (const m of ctx.matchAll(/(?<!["_a-zA-Z])status\s*[,}]/g)) {
    if (best === null || m.index > best.at) best = { at: m.index, status: null, how: "dynamic" };
  }
  return best;
}

/**
 * **语句级**视窗:从最近的 `{` `}` `;` `=>` 之后到调用点。
 *
 * 为什么不能只用「前 900 字符」:那会把同一函数里**上一条语句**的状态码算进来
 * (实测:`self.err_model_not_found(…)` 的 900 字符窗里混进了别的分支的 `::forbidden(`,
 * 于是该码被误判成 403/404 双状态)。语句级窗口 = 「这条表达式自己写了什么状态」。
 * 兜底:语句级取不到时再放宽到 900 字符(信封构造器形态需要跨语句看调用点)。
 */
function statementWindow(text, index) {
  const head = text.slice(0, index);
  const cut = Math.max(
    head.lastIndexOf("{"),
    head.lastIndexOf("}"),
    head.lastIndexOf(";"),
    head.lastIndexOf("=>"),
  );
  return head.slice(cut + 1);
}

/** 调用点所在的最内层函数名(粗粒度:向前找最近 `fn <name>`)。 */
function enclosingFn(head) {
  const hits = [...head.matchAll(/\n\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z0-9_]+)/g)];
  return hits.length ? hits[hits.length - 1][1] : null;
}

/** 调用点所在函数的**起始偏移**(head 内最后一个 fn 声明行首;无 fn = 0)。
 * UNQUADHEXIUM_V1 A-T1 载体改指实测:900 字符兜底窗跨函数边界时,会把**前一个
 * 函数**的状态信号算进本调用点(实测:`gateway_client_error` 的 upstream_transport
 * 臂因隔壁 `lifecycle_error` 的 INTERNAL_SERVER_ERROR 被误观测出 500)。兜底窗
 * 由此钉在函数边界内 —— 跨语句仍放行(信封构造器形态),跨函数杜绝。 */
function enclosingFnStart(head) {
  const hits = [...head.matchAll(/\n\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+/g)];
  return hits.length ? hits[hits.length - 1].index + 1 : 0;
}

/**
 * @returns {Map<string, {statuses:number[], sites:number, files:Set<string>, derivation:Set<string>}>}
 */
export function extractCodes(root) {
  const files = rustSources(root);
  const consts = constCodes(root);
  const raw = [];
  // 声明面(动态码)先入册:它们没有字面量调用点,状态由声明表给出
  for (const [code, status] of declaredCodes(root)) {
    raw.push({
      code,
      status,
      derivation: "declared",
      fn: null,
      file: "declared",
      line: 0,
    });
  }

  // pass ①:逐调用点
  for (const { rel, text } of files) {
    CODE_CALL.lastIndex = 0;
    let m;
    while ((m = CODE_CALL.exec(text)) !== null) {
      const literal = m[1] ?? m[3];
      const code = literal ?? consts.get(m[2] ?? m[4]);
      if (!code) continue; // 常量未解析(动态码)—— 由 knownDynamic 面单独报告
      const head = text.slice(0, m.index);
      const statement = statementWindow(text, m.index);
      const streamError = /(?:yield\s+)?Err\(\s*(?:[a-zA-Z_][a-zA-Z_0-9]*::)*ApiError::new\(/.test(statement)
        && !/GatewayError(?:::[a-z_]+)?\(/.test(statement);
      const sig = streamError
        ? { status: null, how: 'stream' }
        : statusIn(statement)
          ?? statusIn(text.slice(Math.max(0, enclosingFnStart(head), m.index - LOOKBACK), m.index));
      raw.push({
        code,
        status: sig ? sig.status : null,
        derivation: sig ? sig.how : null,
        fn: enclosingFn(head),
        file: rel,
        line: head.split("\n").length,
      });
    }
  }

  // pass ②:营销驱动错误载体(`DriverError::new("code", status, …)`;
  // WO-165 令⑥:驱动判定错误经 DriverError 携带稳定码,不再走 `.with_code`)。
  for (const { rel, text } of files) {
    for (const m of text.matchAll(/DriverError::new\(\s*"([a-z0-9_]+)"\s*,\s*(\d{3})\b/g)) {
      const head = text.slice(0, m.index);
      raw.push({
        code: m[1],
        status: Number(m[2]),
        derivation: "ctor",
        fn: enclosingFn(head),
        file: rel,
        line: head.split("\n").length,
      });
    }
  }

  // pass ③:信封构造器函数的调用点状态(只对 pass ①/② 拿不到状态的调用点补)
  const helperNames = new Set(
    raw.filter((r) => r.status === null && r.fn).map((r) => r.fn),
  );
  const helperStatus = new Map();
  for (const name of helperNames) {
    const call = new RegExp(`\\b${name}\\(`, "g");
    for (const { text } of files) {
      call.lastIndex = 0;
      let m;
      while ((m = call.exec(text)) !== null) {
        // 跳过定义处本身
        const before = text.slice(Math.max(0, m.index - 240), m.index);
        if (new RegExp(`fn\\s+${name}\\s*$`).test(before) || before.includes(`fn ${name}(`)) {
          continue;
        }
        // 调用点**只认语句级**窗口:信封构造器的调用点自带状态
        // (`GatewayError::new(StatusCode::X, err_…)`);放宽到 900 字符会把同一函数
        // 里别的分支的状态算进来(实测 `err_model_not_found` 因此被误判成 403/404 双状态)。
        const sig = statusIn(statementWindow(text, m.index));
        if (sig && sig.status !== null) {
          if (!helperStatus.has(name)) helperStatus.set(name, new Set());
          helperStatus.get(name).add(sig.status);
        }
      }
    }
  }

  const out = new Map();
  for (const r of raw) {
    let status = r.status;
    let how = r.derivation;
    if (status === null && (how === "dynamic" || how === "stream")) {
      // 流内错误没有第二个 HTTP 响应，不能由附近其它语句推造状态码。
    } else if (status === null && r.fn && helperStatus.has(r.fn)) {
      const set = [...helperStatus.get(r.fn)];
      if (set.length === 1) {
        status = set[0];
        how = "helper";
      }
    }
    const e = out.get(r.code) ?? {
      statuses: new Set(),
      sites: 0,
      files: new Set(),
      derivation: new Set(),
      underivableSites: 0,
    };
    e.sites += 1;
    e.files.add(r.file);
    if (status === null) {
      e.underivableSites += 1;
      // 动态站点与「取不到」站点分开记:前者是事实(状态随上游),后者是缺口
      e.derivation.add(how === "dynamic" || how === "stream" ? how : "none");
    } else {
      e.statuses.add(status);
      e.derivation.add(how);
    }
    out.set(r.code, e);
  }
  return out;
}

/** 保护性拒绝闭集(唯一事实源 = `error.rs::PROTECTION_REJECTION_CODES`;此处**读源码**而非复述)。 */
export function protectionCodes(root) {
  const text = fs.readFileSync(
    path.join(root, "rust/interface/platform/src/error.rs"),
    "utf8",
  );
  const m = text.match(/PROTECTION_REJECTION_CODES:\s*\[&str;\s*\d+\]\s*=\s*\[([\s\S]*?)\];/);
  if (!m) return new Set();
  return new Set([...m[1].matchAll(/"([a-z0-9_]+)"/g)].map((x) => x[1]));
}

/** 主责域闭集(唯一事实源 = `error.rs::ERROR_SOURCES`;同上读源码)。 */
export function errorSources(root) {
  const text = fs.readFileSync(
    path.join(root, "rust/interface/platform/src/error.rs"),
    "utf8",
  );
  const m = text.match(/ERROR_SOURCES:\s*\[&str;\s*\d+\]\s*=\s*\[([\s\S]*?)\];/);
  if (!m) return [];
  return [...m[1].matchAll(/"([a-z_]+)"/g)].map((x) => x[1]);
}
