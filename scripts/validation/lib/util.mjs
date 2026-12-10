//! lib/util.mjs — Phase A 公共库:HTTP 客户端(每角色 cookie jar)、断言、用例收集器。

export class Http {
  constructor(base) {
    this.base = base.replace(/\/$/, '');
    this.jars = new Map(); // jarName -> Map(cookieName -> value)
  }
  jar(name) {
    if (!this.jars.has(name)) this.jars.set(name, new Map());
    return this.jars.get(name);
  }
  cookieHeader(name) {
    const jar = this.jars.get(name);
    if (!jar || jar.size === 0) return undefined;
    return [...jar.entries()].map(([k, v]) => `${k}=${v}`).join('; ');
  }
  storeCookies(name, res) {
    const raw = res.headers.getSetCookie ? res.headers.getSetCookie() : [];
    const jar = this.jar(name);
    for (const line of raw) {
      const [pair] = line.split(';');
      const eqi = pair.indexOf('=');
      if (eqi > 0) {
        const k = pair.slice(0, eqi).trim();
        const v = pair.slice(eqi + 1).trim();
        if (v === '' || /expires=Thu, 01 Jan 1970/i.test(line)) jar.delete(k);
        else jar.set(k, v);
      }
    }
  }
  async req(jarName, method, path, opts = {}) {
    const headers = { ...(opts.headers || {}) };
    if (opts.token) headers.authorization = `Bearer ${opts.token}`;
    const ck = jarName ? this.cookieHeader(jarName) : undefined;
    if (ck) headers.cookie = ck;
    let body;
    if (opts.json !== undefined) {
      body = JSON.stringify(opts.json);
      headers['content-type'] = 'application/json';
    } else if (opts.form !== undefined) {
      body = new URLSearchParams(opts.form).toString();
      headers['content-type'] = 'application/x-www-form-urlencoded';
    } else if (opts.raw !== undefined) {
      body = opts.raw;
    }
    if (opts.acceptLanguage) headers['accept-language'] = opts.acceptLanguage;
    const res = await fetch(this.base + path, { method, headers, body, redirect: 'manual', signal: opts.signal });
    if (jarName) this.storeCookies(jarName, res);
    const text = await res.text();
    let json;
    try { json = JSON.parse(text); } catch { json = undefined; }
    return { status: res.status, headers: res.headers, text, json };
  }
}

// ---- 断言 ----
export class AssertionError extends Error {}
export function ok(cond, msg) { if (!cond) throw new AssertionError(msg); }
export function eq(actual, expected, msg) {
  ok(actual === expected, `${msg || 'eq'}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
}
export function approx(actual, expected, tol, msg) {
  ok(Math.abs(actual - expected) <= tol, `${msg || 'approx'}: |${actual} - ${expected}| > ${tol}`);
}
export function status(res, expected, msg) {
  if (res.status !== expected) {
    const body = (res.text || '').slice(0, 300);
    ok(false, `${msg || `status ${expected}`}: got ${res.status} ${body}`);
  }
}
export function code(res, expected, msg) {
  const c = res.json?.error?.code;
  eq(c, expected, msg || `error.code`);
}
export function hasCode(res, expected) {
  return res.json?.error?.code === expected;
}
export function envelopeOk(res) {
  const e = res.json?.error;
  ok(e && typeof e.message === 'string' && typeof e.type === 'string', 'OpenAI 四字段信封缺失');
}
export function sleep(ms) { return new Promise((r) => setTimeout(r, ms)); }

// ---- 测试用 JWT 手工签发(利用执行器生成的 JWT_SECRET;用于过期/异签分支) ----
import crypto from 'node:crypto';
export function signJwt(payload, secretHex) {
  const b64 = (o) => Buffer.from(JSON.stringify(o)).toString('base64url');
  const head = b64({ alg: 'HS256', typ: 'JWT' });
  const body = b64(payload);
  const sig = crypto.createHmac('sha256', Buffer.from(secretHex, 'hex')).update(`${head}.${body}`).digest('base64url');
  return `${head}.${body}.${sig}`;
}

// ---- 用例收集器 ----
export function createT(taskId, filter = '') {
  const results = [];
  const needle = filter.trim().toUpperCase();
  const t = {
    results,
    /** `--filter` 命中(用例 ID 子串,大小写无关)才执行;未命中不计入结果。 */
    enabled(id) {
      return needle === '' || id.toUpperCase().includes(needle);
    },
    async case(id, name, fn) {
      if (!t.enabled(id)) return;
      const started = Date.now();
      try {
        await fn();
        results.push({ id, name, status: 'pass', ms: Date.now() - started });
        process.stdout.write(`  PASS ${id} ${name}\n`);
      } catch (err) {
        results.push({ id, name, status: 'fail', ms: Date.now() - started, error: String(err?.message || err).slice(0, 500) });
        process.stdout.write(`  FAIL ${id} ${name} :: ${String(err?.message || err).split('\n')[0]}\n`);
      }
    },
    skip(id, name, reason) {
      if (!t.enabled(id)) return;
      results.push({ id, name, status: 'skip', reason });
      process.stdout.write(`  SKIP ${id} ${name} :: ${reason}\n`);
    },
    async sub(idPrefix, fn) { /* 供拆步断言:失败时向上抛 */ return fn(); },
  };
  return t;
}

export function summarize(taskId, results) {
  const pass = results.filter((r) => r.status === 'pass').length;
  const fail = results.filter((r) => r.status === 'fail');
  const skip = results.filter((r) => r.status === 'skip');
  process.stdout.write(`\n[${taskId}] pass=${pass} fail=${fail.length} skip=${skip.length}\n`);
  for (const f of fail) process.stdout.write(`  FAIL ${f.id} ${f.name} :: ${f.error}\n`);
  for (const s of skip) process.stdout.write(`  SKIP ${s.id} ${s.name} :: ${s.reason}\n`);
  return { pass, failed: fail.length, skipped: skip.length };
}
