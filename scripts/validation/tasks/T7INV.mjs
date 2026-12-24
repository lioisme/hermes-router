//! T7INV — 数据架构终态不变量 V1–V8 运行时核验器(G5;独立于 T7 用例可跑)。
//! 用法:`node scripts/validation/phase_a.mjs --task T7INV`(或 `invariants.ps1`)。
//! T7 用例矩阵以同一实现复用本模块(单源,避免两套核验漂移)。
import { ok, eq, sleep } from '../lib/util.mjs';

export const meta = { id: 'T7INV', title: '不变量 V1–V8 核验器' };

/** 建链助手:平台实例(执行腿)→ 上游模型 → 平台模型 → 路由(核验器自足)。
 *  RADON_V1 D3:实例 = 唯一创建入口;凭据经管理端子资源写入。 */
async function chain(admin, mockBase, S, name, anchor = 'mock-chat', path = '', cachePrice = 0) {
  const ir = await admin('POST', '/api/v1/admin/provider-instances', {
    json: {
      display_name: `inv-${name}`,
      driver_name: 'custom',
      protocols: ['openai-completions'],
      base_url: mockBase + path,
    },
  });
  ok(ir.status === 201, `instance inv-${name}: ${ir.status} ${ir.text?.slice(0, 150)}`);
  const pi = ir.json.provider_instance;
  // LAWRENCIUM_V1 D1:实例 DTO 不再下发 channel_id;按 slug 反查镜像渠道。
  const list = await admin('GET', '/api/v1/admin/channels?page_size=200');
  const slug = `inv-${name}`.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '');
  const chRow = (list.json.channels ?? []).find((c) => c.slug === slug);
  ok(chRow, `channel mirror inv-${name}`);
  const ch = { id: chRow.id, instance_id: pi.id };
  const kr = await admin('POST', `/api/v1/admin/channels/${ch.id}/credentials`, {
    json: { api_key: 'k', label: 't7inv' },
  });
  ok(kr.status === 201, `credential inv-${name}: ${kr.status} ${kr.text?.slice(0, 150)}`);
  const pr = await admin('POST', '/api/v1/admin/physical-models', { json: { channel_id: ch.id, vendor_model_id: anchor } });
  ok(pr.status === 201, `pm inv-${name}`);
  const pm = pr.json.physical_model ?? pr.json;
  const vr = await admin('POST', '/api/v1/admin/virtual-models', { json: { name: `inv-${name}`, input_price: 10, output_price: 30, cache_price: cachePrice } });
  ok(vr.status === 201, `vm inv-${name}: ${vr.text?.slice(0, 150)}`);
  const vm = vr.json.virtual_model ?? vr.json;
  const rr = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
  ok(rr.status === 201, `route inv-${name}: ${rr.status} ${rr.text?.slice(0, 150)}`);
  return { ch, pm, vm };
}

export async function run(ctx) {
  const { http, base, mockBase, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  const alice = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.alice.token });
  const chat = (model, extra = {}) => http.req(null, 'POST', '/v1/chat/completions', {
    token: S.alice.token, json: { model, messages: [{ role: 'user', content: 'hi' }], ...extra },
  });
  const total = async () => (await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total ?? 0;
  const settle = async (n0, timeout = 20000) => {
    const dl = Date.now() + timeout;
    while (Date.now() < dl) {
      if (await total() > n0) return;
      await sleep(400);
    }
    throw new Error('usage row not settled');
  };
  const { ch, pm, vm } = await chain(admin, mockBase, S, 'base');
  // 计费用例用确定性缓存拆分渠道(/p500-c100)
  const { vm: vmCache } = await chain(admin, mockBase, S, 'cache', 'mock-chat', '/p500-c100', 5);

  // ── V1 用量零丢失 ────────────────────────────────────────────────────────
  await t.case('INV-V1', '用量零丢失:行数只增不减;删除路径后行数不变', async () => {
    const n0 = await total();
    status200(await chat('inv-base'), 'invoke');
    await settle(n0);
    const n1 = await total();
    ok(n1 > n0, `落账 +${n1 - n0}`);
    // 删除路径全覆盖:平台模型 / 上游模型 / 渠道 / 密钥 / 用户。
    // 用**一次性专用链**,不破坏后续用例共享的 inv-base 链(路由腿会被连带删)
    const disposable = await chain(admin, mockBase, S, 'v1tmp');
    const key = await http.req(null, 'POST', '/api/v1/keys', { token: S.alice.token, json: { name: 'inv-v1' } });
    // 创建出参 = 具名信封 `{key:{...}}`(PORTAL_V2 起;旧读 `json.id` 恒 undefined ⇒ DELETE
    // 打成 `/api/v1/keys/undefined` = 400。核验器随契约形状改判,FERRUM_V1 D12 修正。)
    const keyId = key.json.key?.id;
    status200(await http.req(null, 'DELETE', `/api/v1/keys/${keyId}`, { token: S.alice.token }), 'delete key');
    status200(await admin('DELETE', `/api/v1/admin/physical-models/${disposable.pm.id}`), 'delete pm');
    status200(await admin('DELETE', `/api/v1/admin/channels/${disposable.ch.id}`), 'delete channel');
    const u = await admin('POST', '/api/v1/admin/users', { json: { username: 'invv1', password: 'User#12345', email: 'invv1@example.com' } });
    status200(await admin('DELETE', `/api/v1/admin/users/${u.json.user.id}`), 'delete user');
    eq(await total(), n1, '删除路径后行数不变(归因 SET NULL,行保留)');
    // 全仓零 `DELETE FROM call_logs`(静态面由 boundary checks 断言,此处运行时抽验)
    const rows = (await admin('GET', '/api/v1/admin/usage/logs?page_size=5')).json.data ?? [];
    ok(rows.length >= 1, '历史行仍可读');
  });

  // ── V2 时间单源 ──────────────────────────────────────────────────────────
  await t.case('INV-V2', '时间单源:出参 RFC3339;同源可比较;tz 偏移仅影响分桶', async () => {
    const rows = (await admin('GET', '/api/v1/admin/usage/logs?page_size=5')).json.data ?? [];
    ok(rows.length >= 1, '行集非空');
    for (const r of rows) {
      ok(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/.test(r.created_at), `RFC3339 UTC: ${r.created_at}`);
    }
    // 同数据集两种 tz 下 summary 的 calls 恒等(仅分桶边界移动)
    const a = await admin('GET', '/api/v1/admin/usage/summary?tz_offset_minutes=0');
    const b = await admin('GET', '/api/v1/admin/usage/summary?tz_offset_minutes=480');
    eq(a.json.calls ?? a.json.total_calls, b.json.calls ?? b.json.total_calls, 'calls 与 tz 无关');
  });

  // ── V3 计价单点(逐微回算) ───────────────────────────────────────────────
  await t.case('INV-V3', '计价单点:任意行 quote×1e6 与本地公式回算逐微相等', async () => {
    const n0 = await total();
    status200(await chat('inv-cache'), 'cache invoke');
    await settle(n0);
    const rows = (await admin('GET', '/api/v1/admin/usage/logs?page_size=50')).json.data ?? [];
    const hit = rows.find((r) => r.virtual_model_name === 'inv-cache');
    ok(hit, '目标行存在');
    // 渠道 /p500-c100:prompt=500 cached=100 completion=30;三价 10/30/5(USD/1M)
    // 契约出参 = `quote`(折后应结额 USD;`list` 原价同值倍率 1)
    const expect = ((500 - 100) * 10 + 30 * 30 + 100 * 5) * 1.0 / 1e6;
    ok(Number.isFinite(hit.quote), `quote 缺失: ${JSON.stringify({ list: hit.list, quote: hit.quote })}`);
    ok(Math.abs(hit.quote * 1e6 - Math.round(expect * 1e6)) <= 1, `逐微: ${hit.quote} vs ${expect}`);
    for (const r of rows) ok(Number.isFinite(r.quote) && r.quote >= 0, '金额非负有限');
    void vmCache;
  });

  // ── V4 查询门面(双轨恒等) ───────────────────────────────────────────────
  await t.case('INV-V4', '查询唯一门面:/v1 与 /admin 报表同数据集恒等', async () => {
    const u = await admin('GET', '/api/v1/admin/usage/logs?page_size=200&username=alice');
    const v = await http.req(null, 'GET', '/api/v1/usage/logs?page_size=200', { token: S.alice.token });
    const adminRows = (u.json.data ?? []).filter((r) => r.user_id === S.alice.id);
    const userRows = v.json.data ?? [];
    const keyOf = (r) => `${r.request_id}:${r.cost}:${r.total_tokens}`;
    const A = new Set(adminRows.map(keyOf));
    const B = new Set(userRows.map(keyOf));
    ok(B.size > 0, '用户轨行集非空');
    for (const k of B) ok(A.has(k), `用户行在管理轨可见: ${k}`);
    eq(adminRows.length >= userRows.length, true, '管理轨 ⊇ 用户轨');
  });

  // ── V6 鉴权关节 ─────────────────────────────────────────────────────────
  await t.case('INV-V6', '鉴权关节:token_version 递增后旧 token 全端即时 401', async () => {
    const u = await admin('POST', '/api/v1/admin/users', { json: { username: 'invv6', password: 'User#12345', email: 'invv6@example.com' } });
    const uid = u.json.user.id;
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'invv6', password: 'User#12345' } });
    const tok = lg.json.access_token;
    status200(await http.req(null, 'GET', '/api/v1/keys', { token: tok }), '旧 token 可用');
    status200(await admin('POST', `/api/v1/admin/users/${uid}/revoke-sessions`, { json: {} }), 'revoke');
    const after = await http.req(null, 'GET', '/api/v1/keys', { token: tok });
    eq(after.status, 401, `revoke 后即时 401: ${after.status}`);
    const rf = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: lg.json.refresh_token } });
    eq(rf.status, 401, 'refresh 同拒');
    void alice;
  });

  // FERRUM_V1:V7 限流关节随计划/限流域物理退役(模型调用零速率限制);
  // 原 INV-V7 用例删除,不变量编号保持历史连续。

  // ── V8 无孤儿变量 ────────────────────────────────────────────────────────
  await t.case('INV-V8', '无孤儿变量:settings 键集四端对等;PUT 未知键不落库', async () => {
    const s = (await admin('GET', '/api/v1/admin/settings')).json.settings;
    const keys = Object.keys(s).filter((k) => k !== 'updated_at');
    ok(keys.length >= 45, `键数 ${keys.length}`);
    // 前端键表单源(webui settings store)与后端键集对等:抽样关键族
    for (const k of ['registration_enabled', 'email_verification_enabled', 'verification_code_ttl_secs', 'username_min_length', 'error_messages']) {
      ok(k in s, `键 ${k} 在回读面`);
    }
    const before = JSON.stringify(s);
    const put = await admin('PATCH', '/api/v1/admin/settings', { json: { inv_unknown_key_xyz: 1 } });
    ok(put.status === 200 || put.status === 400, `未知键处置: ${put.status}`);
    const after = JSON.stringify((await admin('GET', '/api/v1/admin/settings')).json.settings);
    ok(!after.includes('inv_unknown_key_xyz'), '未知键零落库');
    void before; void base;
  });
}

function status200(res, label) {
  ok(res.status === 200, `${label}: ${res.status} ${res.text?.slice(0, 150)}`);
}
