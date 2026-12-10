//! T0 — 横切矩阵与公共面(22 条)。
import { ok, eq, status, code, envelopeOk, hasCode } from '../lib/util.mjs';
import { readFileSync } from 'node:fs';
import path from 'node:path';

export const meta = { id: 'T0', title: '横切矩阵与公共面' };
const MB = 1024 * 1024;

export async function run(ctx) {
  const { http, base, seed: S, t } = ctx;

  await t.case('X-01', '受保护端点无凭据 → 401(每族代表)', async () => {
    for (const [m, p] of [['GET', '/api/v1/auth/me'], ['GET', '/api/v1/admin/users'], ['GET', '/api/v1/keys'], ['POST', '/v1/chat/completions']]) {
      const r = await http.req(null, m, p, m === 'POST' ? { json: { model: 'vm-chat', messages: [] } } : {});
      eq(r.status, 401, `${m} ${p}`);
      ok(r.json?.error, `${m} ${p} 信封缺失`);
    }
    // STRONTIUM D6/127 起 models_public 出厂 true ⇒ 目录是公开面(不再是 401 族)。
    const pub = await http.req(null, 'GET', '/v1/models');
    status(pub, 200, 'GET /v1/models (models_public=true)');
    eq(pub.json?.object, 'list', '目录信封');
  });

  await t.case('X-02', '伪造/过期 JWT → 401', async () => {
    let r = await http.req(null, 'GET', '/api/v1/auth/me', { token: 'abc.def.ghi' });
    status(r, 401);
    r = await http.req(null, 'GET', '/api/v1/admin/users', { token: 'x.y.z' });
    status(r, 401);
    // 过期:jwt_access_ttl_secs=60(下界)→ 等 61s
    let sr = await http.req(null, 'PATCH', '/api/v1/admin/settings', { token: S.admin, json: { jwt_access_ttl_secs: 60 } });
    status(sr, 200, 'set ttl 60');
    const reg = await http.req(null, 'POST', '/api/v1/auth/register', { json: { username: 'expiry1', password: 'User#12345', email: 'expiry1@example.com' } });
    ok([201, 409].includes(reg.status), 'register expiry1');
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'expiry1', password: 'User#12345' } });
    status(lg, 200);
    const tok = lg.json.access_token;
    // ttl=60 + leeway=5(DID-V-001 修复后)+ 余量
    await new Promise((res) => setTimeout(res, 70000));
    r = await http.req(null, 'GET', '/api/v1/auth/me', { token: tok });
    status(r, 401, 'expired access');
    sr = await http.req(null, 'PATCH', '/api/v1/admin/settings', { token: S.admin, json: { jwt_access_ttl_secs: S.settingsBaseline.jwt_access_ttl_secs } });
    status(sr, 200, 'restore ttl');
  });

  await t.case('X-03', 'revoke-sessions 后旧 access 即时 401 session_revoked', async () => {
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: S.bob.username, password: 'User#12345' } });
    status(lg, 200);
    const oldTok = lg.json.access_token;
    const rv = await http.req(null, 'POST', `/api/v1/admin/users/${S.bob.id}/revoke-sessions`, { token: S.admin });
    status(rv, 200);
    const r = await http.req(null, 'GET', '/api/v1/auth/me', { token: oldTok });
    status(r, 401);
    hasCode(r, 'session_revoked') || eq(r.json?.error?.code, 'session_revoked', 'code');
  });

  await t.case('X-04', 'per-user API key 打 JWT-only 面 → 401', async () => {
    const kc = await http.req(null, 'POST', '/api/v1/keys', { token: S.alice.token, json: { name: 'x04' } });
    status(kc, 201);
    // V52 创建响应 = 嵌套快照 `{key:{…,key:明文}}`(keys.rs:132-148;
    // 前端同形消费 webui/src/api/resources/keys.ts:18-21)
    const key = kc.json.key.key;
    ok(typeof key === 'string' && key.length > 20, 'key plaintext once');
    let r = await http.req(null, 'GET', '/api/v1/auth/me', { token: key });
    status(r, 401, 'key on /auth/me');
    r = await http.req(null, 'GET', '/api/v1/admin/users', { token: key });
    status(r, 401, 'key on /admin');
  });

  await t.case('X-05', '普通用户打 /admin → 403(admin privileges required,code 为空)', async () => {
    const r = await http.req(null, 'GET', '/api/v1/admin/users', { token: S.alice.token });
    status(r, 403);
    ok(r.json?.error?.code == null, `403 code 应为空( got ${JSON.stringify(r.json?.error?.code)})`);
    envelopeOk(r);
  });

  await t.case('X-06', '分页 clamp(page=0、page_size 超界;负值 400 基线)', async () => {
    let r = await http.req(null, 'GET', '/api/v1/admin/users?page=0&page_size=99999', { token: S.admin });
    status(r, 200);
    eq(r.json.page, 1, 'page 0 → 1');
    ok(r.json.page_size <= 100, `page_size clamp (got ${r.json.page_size})`);
    r = await http.req(null, 'GET', '/api/v1/admin/users?page=-3', { token: S.admin });
    eq(r.status, 400, `page 负值 → 400 usize 反序列化基线(got ${r.status})`);
    r = await http.req(null, 'GET', '/api/v1/admin/users?page_size=0', { token: S.admin });
    status(r, 200);
    ok(r.json.page_size >= 1, 'page_size >= 1');
    ok(typeof r.json.total === 'number' && typeof r.json.page === 'number' && typeof r.json.page_size === 'number', 'total/page/page_size 附带');
  });

  await t.case('X-07', '错误信封形态(400/403/404 抽样;admin 404 code 为空)', async () => {
    let r = await http.req(null, 'POST', '/v1/chat/completions', { token: S.alice.token, json: { model: 'vm-chat', messages: [{ role: 'bogus', content: 'x' }] } });
    status(r, 400); envelopeOk(r);
    r = await http.req(null, 'GET', '/api/v1/admin/users/999999', { token: S.admin });
    status(r, 404);
    ok(r.json?.error?.code == null, 'admin 404 code 为空');
    eq(r.json?.error?.message, 'resource not found', 'admin 404 message');
    r = await http.req(null, 'POST', '/api/v1/auth/email/verify', { json: { username_or_email: 'nobody', code: '000000' } });
    status(r, 400); envelopeOk(r);
    eq(r.json.error.type, 'invalid_request_error', 'iam 400 type');
  });

  await t.case('X-08', 'x-request-id 注入', async () => {
    const r = await http.req(null, 'GET', '/health');
    ok(r.headers.get('x-request-id'), 'x-request-id missing');
  });

  await t.case('X-09', '安全头三件套', async () => {
    const r = await http.req(null, 'GET', '/login');
    status(r, 200);
    eq(r.headers.get('x-content-type-options'), 'nosniff', 'nosniff');
    ok(r.headers.get('referrer-policy'), 'referrer-policy');
    eq(r.headers.get('x-frame-options'), 'DENY', 'x-frame-options');
  });

  await t.case('X-10', '请求体上限:推理面 64MB / API 面 8MB → 413', async () => {
    // API 面:超出 1MB,413 能在连接被切断前读到。
    let r = await http.req(null, 'POST', '/api/v1/auth/login', { raw: 'x'.repeat(9 * MB), headers: { 'content-type': 'application/json' } });
    eq(r.status, 413, `api 8MB (got ${r.status})`);
    // 推理面:65MB 远超 socket 缓冲,DefaultBodyLimit 读完上限即拒并关连接 ⇒
    // undici 只看到 RST/EPIPE(拿不到 413 是传输现实,不是上限失效)。用同面 1MB
    // 不触发 413 作对照,两侧共同钉住阈值。
    try {
      r = await http.req(null, 'POST', '/v1/chat/completions', { token: S.alice.token, raw: 'a'.repeat(65 * MB), headers: { 'content-type': 'application/json' } });
      eq(r.status, 413, `gateway 64MB (got ${r.status})`);
    } catch (e) {
      ok(/ECONNRESET|EPIPE|fetch failed/.test(`${e.cause?.code} ${e.message}`), `越限上传须被提前切断 (${e.message})`);
    }
    r = await http.req(null, 'POST', '/v1/chat/completions', { token: S.alice.token, raw: 'a'.repeat(MB), headers: { 'content-type': 'application/json' } });
    ok(r.status !== 413, `gateway 1MB 不得触 413 (got ${r.status})`);
  });

  await t.case('X-11', '/api/v1 与 /v1 未知路径各自 404 兜底', async () => {
    let r = await http.req(null, 'GET', '/api/v1/foo');
    status(r, 404);
    eq(r.json?.error?.message, 'endpoint not found', 'API 404 信封');
    r = await http.req(null, 'GET', '/v1/foo');
    status(r, 404);
    ok(JSON.stringify(r.json).includes('Unrecognized request URL'), 'OpenAI 404 信封');
    r = await http.req(null, 'PATCH', '/v1/foo');
    status(r, 404, 'PATCH 同走 OpenAI 404 兜底');
  });

  await t.case('X-12', 'tz_offset_minutes 越界 → 400(±840 合法)', async () => {
    for (const tz of ['-841', '841']) {
      const r = await http.req(null, 'GET', `/api/v1/usage/summary?tz_offset_minutes=${tz}`, { token: S.alice.token });
      status(r, 400, `tz=${tz}`);
    }
    for (const tz of ['-840', '840']) {
      const r = await http.req(null, 'GET', `/api/v1/usage/summary?tz_offset_minutes=${tz}`, { token: S.alice.token });
      status(r, 200, `tz=${tz}`);
    }
  });

  await t.case('X-13', 'Accept-Language 四语稳定(防枚举面 202 恒定)', async () => {
    for (const lang of ['zh-CN', 'en', 'ja', 'ko']) {
      const r = await http.req(null, 'POST', '/api/v1/auth/resend-verification', { json: { username: 'nobody-x0' }, acceptLanguage: lang });
      status(r, 202, `lang=${lang}`);
    }
  });

  await t.case('X-14', '畸形 JSON/缺 Content-Type → 400', async () => {
    let r = await http.req(null, 'POST', '/api/v1/auth/login', { raw: '{bad json', headers: { 'content-type': 'application/json' } });
    eq(r.status, 400, `iam bad json (got ${r.status})`);
    r = await http.req(null, 'POST', '/v1/chat/completions', { token: S.alice.token, raw: '{bad', headers: { 'content-type': 'application/json' } });
    eq(r.status, 400, `gateway bad json (got ${r.status})`);
    r = await http.req(null, 'POST', '/v1/chat/completions', { token: S.alice.token, raw: 'plain', headers: { 'content-type': 'text/plain' } });
    ok([400, 415].includes(r.status), `wrong content-type (got ${r.status})`);
  });

  // ---- 公共面 ----
  await t.case('PUB-01', '/health 形态与版本', async () => {
    const r = await http.req(null, 'GET', '/health');
    status(r, 200);
    eq(r.json.status, 'ok', 'status');
    ok(['embedded', 'static-dir', 'missing', 'none'].includes(r.json.webui), `webui=${r.json.webui}`);
    const cargo = readFileSync(path.join(ctx.runDir, '../../..', 'Cargo.toml'), 'utf8');
    const ver = cargo.match(/version\s*=\s*"([^"]+)"/)?.[1];
    ok(r.json.version && ver, 'version present');
  });

  await t.case('PUB-02', '/api/v1/public/config 键集零敏感面', async () => {
    const r = await http.req(null, 'GET', '/api/v1/public/config');
    status(r, 200);
    const keys = Object.keys(r.json).sort();
    // HORIZON_V1 D5:增 `validation`(身份校验边界单源 ⇒ 前端零复述数字);
    // 该组只含长度/字符集/四类布尔,零敏感面由下一行正则继续把关
    // 在役 28 键闭集(lib.rs:1000-1200 逐批明定;全部为零敏感**展示位**):
    // 门面/法务/收银台开关(marketing 批次)+ 展示策略组,敏感面由下一行正则继续把关。
    eq(JSON.stringify(keys), JSON.stringify([
      'brand_color', 'brand_name', 'community_groups', 'deployment_role', 'ecosystem_public',
      'email_enabled', 'email_otp_login_enabled', 'footer', 'ingress', 'ingress_lines', 'invite_enabled',
      'invite_required', 'landing_enabled', 'legal_privacy_enabled', 'legal_terms_enabled',
      'login_password_enabled', 'models_public', 'oauth', 'rankings_public',
      'redeem_code_note', 'redeem_code_url', 'registration_enabled', 'settings_degraded',
      'site_avatar_url', 'topup_enabled', 'uptime_window_days', 'validation',
      'verification', 'withdraw_enabled',
    ]), `keys=${keys}`);
    ok(r.json.verification?.code_length >= 4, 'verification.code_length');
    eq(r.json.validation?.username_max, 7, 'validation 组随 D5 下发(缺省策略)');
    ok(Array.isArray(r.json.oauth?.providers), 'oauth.providers 数组');
    ok(!/client_secret|key_cipher|password_hash|jwt_secret|api_key_cipher/i.test(JSON.stringify(r.json)), '零敏感面');
  });

  await t.case('PUB-03', '/metrics 环回放行 + 词表', async () => {
    const r = await http.req(null, 'GET', '/metrics');
    status(r, 200);
    for (const m of ['hermes_router_requests_total', 'hermes_router_errors_total', 'hermes_router_usage_dropped', 'hermes_router_usage_queued']) {
      ok(r.text.includes(m), `metrics 缺 ${m}`);
    }
    t.skip('PUB-03b', '外部非环回 403 分支', '需外部主机源,归 MANUAL 档');
  });

  await t.case('PUB-05', 'SPA 回退(login/console 直访)', async () => {
    for (const p of ['/login', '/console']) {
      const r = await http.req(null, 'GET', p);
      status(r, 200, p);
      ok(r.text.includes('<div id="app"'), `${p} 返回 SPA`);
    }
  });

  await t.case('PUB-07', '/auth 精确例外归还 SPA(AURORA D1 回归)', async () => {
    const r = await http.req(null, 'GET', '/auth?code=abc&state=def');
    status(r, 200);
    ok(r.text.includes('<div id="app"'), '/auth 精确路径返回 SPA');
  });

  await t.case('PUB-06', 'API 前缀永不回退 SPA', async () => {
    let r = await http.req(null, 'GET', '/api/v1/admin/foo');
    status(r, 404);
    ok(!(r.text || '').includes('<div id="app"'), '/api/v1/admin/* 不得回退 SPA');
    r = await http.req(null, 'GET', '/api/v1/foo');
    status(r, 404);
    ok(!(r.text || '').includes('<div id="app"'), '/api/v1/* 不得回退 SPA');
  });

  await t.case('PUB-08', '/assets immutable 缓存', async () => {
    const home = await http.req(null, 'GET', '/');
    const m = home.text.match(/\/assets\/[\w./-]+\.(?:js|css)/);
    ok(m, '找到 assets 引用');
    const r = await http.req(null, 'GET', '/' + m[0].replace(/^\//, ''));
    status(r, 200);
    ok((r.headers.get('cache-control') || '').includes('immutable'), `cache-control=${r.headers.get('cache-control')}`);
  });
}
