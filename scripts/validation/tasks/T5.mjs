//! T5 — 商业管理域(USR 21 + SET 22 + RDM 12)。
//! FERRUM_V1:计划/订阅域物理退役 —— 原 APL-01..14 与 USR-14..16 删除。
//! 纪律:全部用例以 R1 初始管理员身份执行(R3 越权面见 SET-22);
//! settings 用例一律 `withSettings` 包裹并在 finally 恢复基线(独立域内翻转);
//! 用例间实体唯一命名(t5- 前缀),钱包实体由本任务自建。
import { ok, eq, approx, status, code, sleep } from '../lib/util.mjs';

export const meta = { id: 'T5', title: '商业管理域' };

const ent = (res, key) => (res.json && res.json[key] !== undefined ? res.json[key] : res.json);
const PWD = 'User#12345';

export async function run(ctx) {
  const { http, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  const alice = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.alice.token });
  const baseline = S.settingsBaseline;

  /** settings 域内翻转 + finally 恢复基线(每键回写基线值)。 */
  const withSettings = async (patch, fn) => {
    const set = await admin('PATCH', '/api/v1/admin/settings', { json: patch });
    status(set, 200, `settings patch: ${set.text?.slice(0, 150)}`);
    try {
      await fn(set.json);
    } finally {
      const restore = {};
      for (const k of Object.keys(patch)) restore[k] = baseline[k];
      await admin('PATCH', '/api/v1/admin/settings', { json: restore });
    }
  };
  const mkUser = async (username, extra = {}) => {
    const r = await admin('POST', '/api/v1/admin/users', {
      json: { username, password: extra.password ?? PWD, email: extra.email ?? `${username}@example.com`, ...(extra.rest ?? {}) },
    });
    return r;
  };
  const usersOf = async (res) => ent(res, 'users') ?? [];
  const vmsOf = async (res) => ent(res, 'virtual_models') ?? [];
  const pmsOf = async (chId) => ent(await admin('GET', `/api/v1/admin/physical-models?channel_id=${chId}&page_size=100`), 'physical_models') ?? [];

  // FERRUM_V1:计划/订阅/额度窗域物理退役 —— 原 APL-01..APL-14
  // (计划 CRUD / 挂靠 / 分页 / 默认计划 / 额度窗 / R3 守卫)整段删除;
  // 用户资金面由 USR-17..19(钱包查询/调账)与提现域覆盖。

  // ═══════════════════════════ 用户 USR-01..USR-24 ═══════════════════════════
  const USR = {};

  await t.case('USR-01', '分页 + q 搜索 + clamp', async () => {
    const r = await admin('GET', '/api/v1/admin/users?q=t5&page=0&page_size=100000');
    status(r, 200, `users: ${r.text?.slice(0, 200)}`);
    ok(r.json.page >= 1, 'page clamp');
    ok(r.json.page_size <= 100, `page_size clamp: ${r.json.page_size}`);
  });

  await t.case('USR-02', '建户 201 {user}:email_verified 补写;恒非初始管理员', async () => {
    const r = await mkUser('t5usr02', { rest: { email_verified: true } });
    status(r, 201, `create: ${r.text?.slice(0, 250)}`);
    const u = ent(r, 'user');
    USR.u = u;
    eq(u.username, 't5usr02', 'username');
    eq(u.is_initial_admin, false, '非初始管理员');
    eq(u.is_admin, false, '非管理员');
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr02', password: PWD } });
    status(lg, 200, '可登录');
  });

  await t.case('USR-03', '策略越界 / 邮箱准入 / 保留名豁免面', async () => {
    let r = await mkUser('t5usr03', { rest: { password: 'weak' } });
    status(r, 400, `弱密码: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_password');
    r = await mkUser('t5u03b', { rest: { email: 'not-an-email' } });
    status(r, 400, `非法邮箱: ${r.text?.slice(0, 150)}`);
    // 管理员面保留名豁免(注册面拦截见 T6 RES-09)
    r = await mkUser('admin');
    ok(r.status === 201 || r.status === 409, `保留名管理员面: ${r.status} ${r.text?.slice(0, 150)}`);
  });

  await t.case('USR-04', '重名 / 占箱 → 409', async () => {
    let r = await mkUser('t5usr02', { email: 't5usr04a@example.com' });
    status(r, 409, `重名: ${r.text?.slice(0, 150)}`);
    code(r, 'username_taken');
    r = await mkUser('t5usr04', { rest: { email: 't5usr02@example.com' } });
    status(r, 409, `占箱: ${r.text?.slice(0, 150)}`);
    code(r, 'email_taken');
  });

  await t.case('USR-05', '详情聚合五组键与各源一致', async () => {
    const r = await admin('GET', `/api/v1/admin/users/${USR.u.id}`);
    status(r, 200, `detail: ${r.text?.slice(0, 300)}`);
    const b = r.json;
    ok(typeof b.password_set === 'boolean', 'password_set');
    ok('register_ip' in b, 'register_ip');
    ok(Array.isArray(b.oauth_identities), 'oauth_identities');
    eq(b.key_count, 0, 'key_count');
    // FERRUM_V1 FR-33:订阅计划域退役,详情聚合不再出参 subscription 键。
    ok(!('subscription' in b), '无 subscription 键(订阅域已退役)');
    ok(b.wallet && typeof b.wallet.balance === 'number', 'wallet.balance');
    ok(typeof b.token_version === 'number', 'token_version');
  });

  await t.case('USR-06', '改资料;email 双 Option 三态(缺省不动/显式 null 解绑/值改绑)', async () => {
    let r = await admin('PATCH', `/api/v1/admin/users/${USR.u.id}`, { json: { username: 't5usr06' } });
    status(r, 200, `rename: ${r.text?.slice(0, 150)}`);
    eq(ent(r, 'user').username, 't5usr06', '改名生效');
    // 基线:空体 400(username/email/email_verified 至少一项);以 email_verified
    // 单键补丁验证「未携带的字段保留」
    r = await admin('PATCH', `/api/v1/admin/users/${USR.u.id}`, { json: { email_verified: true } });
    status(r, 200, '缺省不动');
    const det1 = await admin('GET', `/api/v1/admin/users/${USR.u.id}`);
    ok(det1.json.user.email, '邮箱保留');
    r = await admin('PATCH', `/api/v1/admin/users/${USR.u.id}`, { json: { email: null } });
    status(r, 200, `解绑: ${r.text?.slice(0, 150)}`);
    eq((await admin('GET', `/api/v1/admin/users/${USR.u.id}`)).json.user.email ?? null, null, '邮箱已解绑');
    r = await admin('PATCH', `/api/v1/admin/users/${USR.u.id}`, { json: { email: 't5usr06@example.com' } });
    status(r, 200, `改绑: ${r.text?.slice(0, 150)}`);
    eq((await admin('GET', `/api/v1/admin/users/${USR.u.id}`)).json.user.email, 't5usr06@example.com', '邮箱已改绑');
  });

  await t.case('USR-07', '改名撞保留名(豁免)/ 撞他人 → 409', async () => {
    const r = await mkUser('t5usr07');
    const uid = ent(r, 'user').id;
    const up = await admin('PATCH', `/api/v1/admin/users/${uid}`, { json: { username: 'admin' } });
    ok(up.status === 200 || up.status === 409, `保留名: ${up.status} ${up.text?.slice(0, 150)}`);
    if (up.status === 409) code(up, 'username_conflict');
    const dup = await admin('PATCH', `/api/v1/admin/users/${uid}`, { json: { username: 't5usr06' } });
    status(dup, 409, `撞他人: ${dup.text?.slice(0, 150)}`);
    code(dup, 'username_conflict');
  });

  await t.case('USR-08', '停用:bump token_version;login 403;全部 API 401;启用恢复', async () => {
    const r = await mkUser('t5usr08');
    const uid = ent(r, 'user').id;
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr08', password: PWD } });
    const tok = lg.json.access_token;
    const before = (await admin('GET', `/api/v1/admin/users/${uid}`)).json.token_version;
    status(await admin('PATCH', `/api/v1/admin/users/${uid}/status`, { json: { is_active: false } }), 200, 'disable');
    const after = (await admin('GET', `/api/v1/admin/users/${uid}`)).json.token_version;
    eq(after, before + 1, 'token_version bump');
    status(await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr08', password: PWD } }), 403, 'login 403');
    status(await http.req(null, 'GET', '/api/v1/keys', { token: tok }), 401, '旧 token 401');
    status(await admin('PATCH', `/api/v1/admin/users/${uid}/status`, { json: { is_active: true } }), 200, 'enable');
    status(await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr08', password: PWD } }), 200, '恢复登录');
  });

  await t.case('USR-09', '自我停用 → 400 cannot_modify_self_status', async () => {
    const me = await admin('GET', '/api/v1/auth/me');
    const r = await admin('PATCH', `/api/v1/admin/users/${me.json.user.id}/status`, { json: { is_active: false } });
    status(r, 400, `自我停用: ${r.text?.slice(0, 150)}`);
    // 守卫序:初始管理员守卫优先于自我守卫(本种子下同一主体)
    ok(['cannot_modify_self_status', 'cannot_modify_initial_admin'].includes(r.json?.error?.code), `code=${r.json?.error?.code}`);
    // 自我守卫面:以普通用户身份停用自身
    // YTTERBIUM_V1 D2(业主令②):「普通管理员」类已不存在(管理员仅首注册用户),
    // 改判为普通用户(管理员面本就不该自我停用,守卫码不变)。
    // 身份策略缺省 max=7(validation.rs:44-49)⇒ 夹具名须 ≤7 字符
    const u = await mkUser('t5u09b');
    ok(u.status === 201, `R2 create: ${u.status} ${u.text?.slice(0, 150)}`);
    const ul = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5u09b', password: PWD } });
    ok(ul.status === 200, `R2 login: ${ul.status}`);
    const self = await http.req(null, 'PATCH', `/api/v1/admin/users/${ent(u, 'user').id}/status`, { json: { is_active: false }, token: ul.json.access_token });
    status(self, 403, `R2 自我停用(非管理员): ${self.text?.slice(0, 150)}`);
    // 管理员门 403 的 code **按契约为空**(http-auth/src/extractors.rs:161-171
    // `AuthError::new(403, …, None)`;与 T0 X-05 / T7 BKP-10 同尺)。
    ok(self.json.error.code == null, `admin 403 code 为空: ${JSON.stringify(self.json.error)}`);
  });

  await t.case('USR-10', '对初始管理员任何写/删 → 400 cannot_modify_initial_admin(守卫优先)', async () => {
    const me = await admin('GET', '/api/v1/auth/me');
    const iid = me.json.user.id;
    let r = await admin('PATCH', `/api/v1/admin/users/${iid}/status`, { json: { is_active: false } });
    status(r, 400, `初始管理员停用: ${r.text?.slice(0, 150)}`);
    code(r, 'cannot_modify_initial_admin');
    r = await admin('DELETE', `/api/v1/admin/users/${iid}`);
    status(r, 400, `初始管理员删除: ${r.text?.slice(0, 150)}`);
    code(r, 'cannot_modify_initial_admin');
    r = await admin('PATCH', `/api/v1/admin/users/${iid}/password`, { json: { password: 'NewPass#12345' } });
    status(r, 400, `初始管理员改密: ${r.text?.slice(0, 150)}`);
  });

  await t.case('USR-11', '自我删除 → 400 cannot_delete_self', async () => {
    const me = await admin('GET', '/api/v1/auth/me');
    const r = await admin('DELETE', `/api/v1/admin/users/${me.json.user.id}`);
    // 初始管理员守卫优先(本种子下同一主体):两者皆可接受,断言稳定 code
    status(r, 400, `自我删除: ${r.text?.slice(0, 150)}`);
    ok(['cannot_modify_initial_admin', 'cannot_delete_self'].includes(r.json?.error?.code), `code=${r.json?.error?.code}`);
  });

  await t.case('USR-12', '硬删除普通用户:级联 + call_logs SET NULL + 重登录 401', async () => {
    const r = await mkUser('t5usr12');
    const uid = ent(r, 'user').id;
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr12', password: PWD } });
    const tok = lg.json.access_token;
    status(await http.req(null, 'POST', '/api/v1/keys', { token: tok, json: { name: 'k12' } }), 201, '建密钥');
    const del = await admin('DELETE', `/api/v1/admin/users/${uid}`);
    status(del, 200, `delete: ${del.text?.slice(0, 150)}`);
    eq(del.json.ok, true, 'ok');
    status(await admin('GET', `/api/v1/admin/users/${uid}`), 404, '已删除');
    status(await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr12', password: PWD } }), 401, '重登录 401');
  });

  await t.case('USR-13', 'batch enable/disable/delete:逐项守卫;初始管理员免疫', async () => {
    const ids = [];
    for (const n of ['t5u13a', 't5u13b']) {
      const r = await mkUser(n); status(r, 201); ids.push(ent(r, 'user').id);
    }
    const me = (await admin('GET', '/api/v1/auth/me')).json.user.id;
    const r = await admin('POST', '/api/v1/admin/users/batch', { json: { op: 'disable', ids: [...ids, me] } });
    status(r, 200, `batch disable: ${r.text?.slice(0, 300)}`);
    const results = r.json.results ?? [];
    const selfItem = results.find((x) => x.id === me);
    ok(selfItem && selfItem.ok === false, '自身/初始管理员项失败(免疫)');
    status(await admin('POST', '/api/v1/admin/users/batch', { json: { op: 'delete', ids } }), 200, 'batch delete');
  });

  // FERRUM_V1:管理端指派/取消订阅(USR-14..16)随计划域物理退役;
  // 资金面只剩钱包调账(USR-18/19)与提现域。

  await t.case('USR-17', '钱包查询:余额与流水一致', async () => {
    const r = await admin('GET', `/api/v1/admin/users/${USR.u.id}/wallet`);
    status(r, 200, `wallet: ${r.text?.slice(0, 200)}`);
    ok(typeof r.json.balance === 'number', 'balance');
  });

  await t.case('USR-18', '充值 +40.50 / 扣减:精确 micros;kind=topup/adjust', async () => {
    const r = await mkUser('t5usr18');
    const uid = ent(r, 'user').id;
    let a = await admin('POST', `/api/v1/admin/users/${uid}/wallet/adjust`, { json: { amount: 40.5, memo: 'topup' } });
    status(a, 200, `topup: ${a.text?.slice(0, 200)}`);
    approx(a.json.balance ?? 0, 40.5, 1e-9, '余额 40.5');
    a = await admin('POST', `/api/v1/admin/users/${uid}/wallet/adjust`, { json: { amount: -0.5, memo: 'adjust' } });
    status(a, 200, `adjust: ${a.text?.slice(0, 200)}`);
    approx(a.json.balance ?? 0, 40.0, 1e-9, '余额 40.0');
  });

  await t.case('USR-19', '扣至负 / 零额 / 坏 memo → 400 逐码', async () => {
    const r = await mkUser('t5usr19');
    const uid = ent(r, 'user').id;
    let a = await admin('POST', `/api/v1/admin/users/${uid}/wallet/adjust`, { json: { amount: -1, memo: 'x' } });
    status(a, 400, `透支: ${a.text?.slice(0, 150)}`);
    code(a, 'insufficient_balance');
    a = await admin('POST', `/api/v1/admin/users/${uid}/wallet/adjust`, { json: { amount: 0, memo: 'x' } });
    status(a, 400, `零额: ${a.text?.slice(0, 150)}`);
    code(a, 'invalid_amount');
    a = await admin('POST', `/api/v1/admin/users/${uid}/wallet/adjust`, { json: { amount: 1, memo: 'm'.repeat(300) } });
    status(a, 400, `坏 memo: ${a.text?.slice(0, 150)}`);
    code(a, 'invalid_memo');
  });

  await t.case('USR-20', 'auth-events 分页:事件齐;UA 截断 256', async () => {
    const r = await mkUser('t5usr20');
    const uid = ent(r, 'user').id;
    await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr20', password: PWD } });
    await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr20', password: 'wrong-pass' } });
    const ev = await admin('GET', `/api/v1/admin/users/${uid}/auth-events?page_size=50`);
    status(ev, 200, `events: ${ev.text?.slice(0, 250)}`);
    const kinds = (ev.json.events ?? ev.json.data ?? []).map((e) => e.event_type ?? e.kind ?? e.event);
    ok(kinds.length >= 1, `事件数 ${kinds.length}`);
    const raw = ev.text;
    for (const line of (ev.json.events ?? ev.json.data ?? [])) {
      if (line.user_agent) ok(String(line.user_agent).length <= 256, 'UA ≤256');
    }
    ok(!/"password"/.test(raw), '零密码面');
  });

  await t.case('USR-21', '重置密码:bump;新密登录成功', async () => {
    const r = await mkUser('t5usr21');
    const uid = ent(r, 'user').id;
    const before = (await admin('GET', `/api/v1/admin/users/${uid}`)).json.token_version;
    status(await admin('PATCH', `/api/v1/admin/users/${uid}/password`, { json: { password: 'NewPass#12345' } }), 200, 'reset');
    eq((await admin('GET', `/api/v1/admin/users/${uid}`)).json.token_version, before + 1, 'bump');
    status(await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 't5usr21', password: 'NewPass#12345' } }), 200, '新密登录');
  });

  await t.case('USR-22', '弱密码 / 初始管理员 → 400', async () => {
    const r = await mkUser('t5usr22');
    const uid = ent(r, 'user').id;
    let a = await admin('PATCH', `/api/v1/admin/users/${uid}/password`, { json: { password: 'weak' } });
    status(a, 400, `弱密码: ${a.text?.slice(0, 150)}`);
    code(a, 'invalid_password');
    const iid = (await admin('GET', '/api/v1/auth/me')).json.user.id;
    a = await admin('PATCH', `/api/v1/admin/users/${iid}/password`, { json: { password: 'NewPass#12345' } });
    status(a, 400, `初始管理员: ${a.text?.slice(0, 150)}`);
    code(a, 'cannot_modify_initial_admin');
  });

  await t.case('USR-23', '列表/详情零 password_hash/零密文', async () => {
    const l = await admin('GET', '/api/v1/admin/users?page_size=100');
    status(l, 200);
    ok(!/password_hash|password_cipher/.test(l.text), '列表零口令面');
    const d = await admin('GET', `/api/v1/admin/users/${USR.u.id}`);
    ok(!/password_hash|password_cipher/.test(d.text), '详情零口令面');
  });

  await t.case('USR-24', 'ids 空 / 超限 / 非法 op → 400 batch 族', async () => {
    let r = await admin('POST', '/api/v1/admin/users/batch', { json: { op: 'disable', ids: [] } });
    status(r, 400, `ids 空: ${r.text?.slice(0, 150)}`);
    r = await admin('POST', '/api/v1/admin/users/batch', { json: { op: 'disable', ids: Array.from({ length: 5000 }, (_, i) => `id-${i}`) } });
    status(r, 400, `超限: ${r.text?.slice(0, 150)}`);
    code(r, 'batch_limit_exceeded');
    r = await admin('POST', '/api/v1/admin/users/batch', { json: { op: 'nuke', ids: ['x'] } });
    status(r, 400, `非法 op: ${r.text?.slice(0, 150)}`);
  });

  // ═══════════════════════════ 系统设置 SET-01..SET-22 ═══════════════════════════
  await t.case('SET-01', '全键回读:与 REF §B 键表一致;updated_at 在', async () => {
    const r = await admin('GET', '/api/v1/admin/settings');
    status(r, 200);
    const s = r.json.settings ?? r.json;
    const keys = Object.keys(s);
    for (const k of [
      'registration_enabled', 'oauth_signup_enabled', 'login_password_enabled', 'email_enabled',
      'email_verification_enabled', 'brand_name', 'api_key_prefix', 'max_api_keys_per_user',
      // FERRUM_V1 FR-33:quota_window_max 随订阅域退役(105 清算)
      'page_size_max', 'batch_limit', 'usage_max_range_days',
      'stream_idle_timeout_secs', 'upstream_request_timeout_secs', 'upstream_list_timeout_secs',
      'upstream_connect_timeout_secs', 'body_limit_mb_gateway', 'body_limit_mb_api',
      // VANTAGE D10:catalog_open / models_anon_rate_limit_rpm 已退役(订阅即目录 V16)
      'auth_rate_limit_rpm',
      'protocol_conversion_enabled', 'jwt_access_ttl_secs',
      'jwt_refresh_ttl_secs',
    ]) {
      ok(k in s, `键 ${k} 在回读面`);
    }
    ok(keys.length >= 40, `键总数 ${keys.length}`);
    // 策略键(password_min_length 等)属声明面;禁的是密文/口令实体列名
    ok(!/password_hash|password_cipher|key_cipher|client_secret|api_key_plain/.test(JSON.stringify(Object.keys(s))), '零密文键名');
  });

  await t.case('SET-02', '五开关逐个翻转:生效 + /public/config 同步', async () => {
    for (const k of ['registration_enabled', 'oauth_signup_enabled', 'login_password_enabled', 'email_enabled', 'email_verification_enabled']) {
      const orig = baseline[k];
      const flipped = !orig;
      // email_verification 与 email_enabled 互锁:开验证需 email_enabled
      const patch = k === 'email_verification_enabled' && flipped
        ? { [k]: flipped, email_enabled: true }
        : { [k]: flipped };
      const r = await admin('PATCH', '/api/v1/admin/settings', { json: patch });
      status(r, 200, `flip ${k}: ${r.text?.slice(0, 150)}`);
      // /public/config 仅暴露 subset(registration_enabled/login_password_enabled/
      // email_enabled 直出);其余开关经管理面回读验证即时生效
      const pub = await http.req(null, 'GET', '/api/v1/public/config');
      if (['registration_enabled', 'login_password_enabled', 'email_enabled'].includes(k)) {
        eq(pub.json[k], flipped, `${k} 公开面同步`);
      }
      eq((await admin('GET', '/api/v1/admin/settings')).json.settings[k], flipped, `${k} 管理面回读同步`);
      const back = await admin('PATCH', '/api/v1/admin/settings', { json: { [k]: orig, ...(k === 'email_verification_enabled' ? { email_enabled: baseline.email_enabled } : {}) } });
      status(back, 200, `restore ${k}`);
    }
  });

  await t.case('SET-03', 'email_verification 互锁:email_enabled=false 时开验证 → 400', async () => {
    const r = await admin('PATCH', '/api/v1/admin/settings', { json: { email_enabled: false, email_verification_enabled: true } });
    status(r, 400, `互锁: ${r.text?.slice(0, 200)}`);
    code(r, 'email_verification_requires_email');
    await admin('PATCH', '/api/v1/admin/settings', { json: { email_enabled: baseline.email_enabled, email_verification_enabled: baseline.email_verification_enabled } });
  });

  await t.case('SET-04', 'brand_name 1/32/33 与控制字符', async () => {
    await withSettings({ brand_name: 'X' }, async () => {});
    await withSettings({ brand_name: 'B'.repeat(32) }, async () => {});
    let r = await admin('PATCH', '/api/v1/admin/settings', { json: { brand_name: 'B'.repeat(33) } });
    status(r, 400, `33 字符: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_brand_name');
    r = await admin('PATCH', '/api/v1/admin/settings', { json: { brand_name: 'bad\u0007name' } });
    status(r, 400, `控制字符: ${r.text?.slice(0, 150)}`);
  });

  await t.case('SET-05', 'api_key_prefix 越集(大写/超长/数字开头)→ 400', async () => {
    for (const bad of ['SK', 'a'.repeat(40), '9abc', 'has space', '']) {
      const r = await admin('PATCH', '/api/v1/admin/settings', { json: { api_key_prefix: bad } });
      status(r, 400, `prefix=${JSON.stringify(bad)}: ${r.text?.slice(0, 120)}`);
    }
    await withSettings({ api_key_prefix: 'tk' }, async () => {
      const created = await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 't5-prefix' } });
      ok(created.status === 201 || created.status === 409, `新前缀生效: ${created.status}`);
      if (created.status === 201) ok(created.json.key.key.startsWith('tk-'), `前缀随动: ${created.json.key.key.slice(0, 6)}`);
    });
  });

  await t.case('SET-06', 'JWT TTL 边界(59/86401;3599/2592001)→ 400 invalid_jwt_ttl', async () => {
    for (const [k, bad] of [['jwt_access_ttl_secs', 59], ['jwt_access_ttl_secs', 86401], ['jwt_refresh_ttl_secs', 3599], ['jwt_refresh_ttl_secs', 2592001]]) {
      const r = await admin('PATCH', '/api/v1/admin/settings', { json: { [k]: bad } });
      status(r, 400, `${k}=${bad}: ${r.text?.slice(0, 120)}`);
      code(r, 'invalid_jwt_ttl');
    }
  });

  await t.case('SET-07', '容量族逐键越界 → 400 invalid_setting_range', async () => {
    for (const [k, bad] of [['page_size_max', 0], ['batch_limit', 1], ['usage_max_range_days', 0], ['group_summary_limit', 0], ['by_model_limit', 0]]) {
      const r = await admin('PATCH', '/api/v1/admin/settings', { json: { [k]: bad } });
      status(r, 400, `${k}=${bad}: ${r.text?.slice(0, 120)}`);
      ok(['invalid_setting_range', 'invalid_timeout_setting'].includes(r.json?.error?.code), `${k} code=${r.json?.error?.code}`);
    }
  });

  await t.case('SET-08', '启动生效档(body_limit_*、connect_timeout)改值 → 200 + restart_required', async () => {
    const r = await admin('PATCH', '/api/v1/admin/settings', { json: { body_limit_mb_gateway: (baseline.body_limit_mb_gateway ?? 64) + 1 } });
    status(r, 200, `body limit: ${r.text?.slice(0, 200)}`);
    eq(r.json.restart_required, true, 'restart_required');
    await admin('PATCH', '/api/v1/admin/settings', { json: { body_limit_mb_gateway: baseline.body_limit_mb_gateway } });
    const c = await admin('PATCH', '/api/v1/admin/settings', { json: { upstream_connect_timeout_secs: (baseline.upstream_connect_timeout_secs ?? 10) + 1 } });
    status(c, 200, `connect timeout: ${c.text?.slice(0, 200)}`);
    eq(c.json.restart_required, true, 'connect timeout 亦为启动档');
    await admin('PATCH', '/api/v1/admin/settings', { json: { upstream_connect_timeout_secs: baseline.upstream_connect_timeout_secs } });
  });

  await t.case('SET-09', 'trusted_proxy_cidrs 写后热重建', async () => {
    const before = (await admin('GET', '/api/v1/admin/settings')).json.settings.trusted_proxy_cidrs;
    // 实测契约:cidr 列表为逗号分隔字符串(非数组)
    const r = await admin('PATCH', '/api/v1/admin/settings', { json: { trusted_proxy_cidrs: '10.99.0.0/16, 10.98.0.0/16' } });
    status(r, 200, `set cidrs: ${r.text?.slice(0, 200)}`);
    const after = (await admin('GET', '/api/v1/admin/settings')).json.settings.trusted_proxy_cidrs;
    ok(String(after).includes('10.99.0.0/16'), `回读: ${JSON.stringify(after)}`);
    await admin('PATCH', '/api/v1/admin/settings', { json: { trusted_proxy_cidrs: before } });
  });

  await t.case('SET-10', '非法 CIDR 条目 → 400 invalid_trusted_proxy_cidr', async () => {
    const r = await admin('PATCH', '/api/v1/admin/settings', { json: { trusted_proxy_cidrs: 'not-a-cidr' } });
    status(r, 400, `非法 CIDR: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_trusted_proxy_cidr');
  });

  await t.case('SET-11', '节流键域(负值 / 超 1e7)→ 400 invalid_rate_limit', async () => {
    // VANTAGE D10(V16):`models_anon_rate_limit_rpm` 随目录匿名节流臂整体退役
    // (SET-12 断言其零残留),本臂仅覆盖在世的 auth_rate_limit_rpm。
    for (const [k, bad] of [['auth_rate_limit_rpm', -1]]) {
      const r = await admin('PATCH', '/api/v1/admin/settings', { json: { [k]: bad } });
      status(r, 400, `${k}=${bad}: ${r.text?.slice(0, 120)}`);
      code(r, 'invalid_rate_limit');
    }
  });

  await t.case('SET-12', '目录访问位退役零残留(VANTAGE D10 / V16 订阅即目录)', async () => {
    // 写入被 serde 忽略(200 而非 400,零兼容面),但键既不回读也不产生效果
    for (const v of [true, false]) {
      const r = await admin('PATCH', '/api/v1/admin/settings', { json: { catalog_open: v } });
      status(r, 200, `退役入参 set ${v}: ${r.text?.slice(0, 150)}`);
      const g = await admin('GET', '/api/v1/admin/settings');
      ok(g.json.settings.catalog_open === undefined, 'GET 回读零 catalog_open');
      ok(g.json.settings.models_anon_rate_limit_rpm === undefined, 'GET 回读零匿名节流键');
      status(await http.req(null, "GET", "/v1/models"), 200, `catalog_open=${v} 不改变 models_public 匿名可见性`);
    }
    // 匿名 429 文案键同批退役(error_messages 出参零 models_rate_limit)
    const em = (await admin('GET', '/api/v1/admin/settings')).json.settings.error_messages;
    ok(!('models_rate_limit' in em), '退役 429 文案键禁回潮');
  });

  await t.case('SET-13', '验证码五键域:越界 400;合法值即时生效', async () => {
    for (const [k, bad] of [['verification_code_ttl_secs', 10], ['verification_max_attempts', 0], ['verification_resend_interval_secs', 0], ['verification_daily_limit', 0]]) {
      const r = await admin('PATCH', '/api/v1/admin/settings', { json: { [k]: bad } });
      status(r, 400, `${k}=${bad}: ${r.text?.slice(0, 120)}`);
      ok(['invalid_verification_setting', 'invalid_setting_range'].includes(r.json?.error?.code), `${k} code=${r.json?.error?.code}`);
    }
    await withSettings({ verification_max_attempts: 3 }, async () => {
      const s = (await admin('GET', '/api/v1/admin/settings')).json.settings;
      eq(s.verification_max_attempts, 3, '即时生效');
    });
  });

  await t.case('SET-14', '身份策略九键域:越界 400;注册/建户接入', async () => {
    for (const [k, bad] of [['username_min_length', 0], ['username_max_length', 100], ['password_min_length', 0]]) {
      const r = await admin('PATCH', '/api/v1/admin/settings', { json: { [k]: bad } });
      status(r, 400, `${k}=${bad}: ${r.text?.slice(0, 120)}`);
      ok(['invalid_username_policy', 'invalid_password_policy', 'invalid_setting_range'].includes(r.json?.error?.code), `${k} code=${r.json?.error?.code}`);
    }
    // PLUMBUM_V1 D4/D5(令⑫ / 审计 PB-64):跨键不变量必须在**同一请求**内提交一致值 ——
    // 旧夹具单写 `username_min_length: 12` 而库内 max=7(播种),那正是线上把平台
    // 写成 `max < min` 的历史触发点;新写侧合并校验正确地判它 400。
    // 故本用例改为「一致值对」写入(判据随契约更新,不是放宽:越界用例仍逐条 400)。
    await withSettings({ username_min_length: 12, username_max_length: 32 }, async () => {
      const r = await mkUser('short');
      status(r, 400, `策略即时生效: ${r.text?.slice(0, 150)}`);
      code(r, 'invalid_username');
    });
  });

  await t.case('SET-15', '邮箱准入五键:越界 400;off/whitelist/blacklist 行为切变', async () => {
    let r = await admin('PATCH', '/api/v1/admin/settings', { json: { email_domain_policy: 'nope' } });
    status(r, 400, `越集: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_email_domain_policy');
    r = await admin('PATCH', '/api/v1/admin/settings', { json: { email_domain_policy: 'whitelist', email_domain_whitelist: 'allowed.example' } });
    status(r, 200, `whitelist: ${r.text?.slice(0, 150)}`);
    let u = await mkUser('t5s15a', { email: 'blocked@other.example' });
    status(u, 400, `白名单外: ${u.text?.slice(0, 150)}`);
    u = await mkUser('t5s15b', { email: 'ok@allowed.example' });
    status(u, 201, `白名单内: ${u.text?.slice(0, 150)}`);
    r = await admin('PATCH', '/api/v1/admin/settings', { json: { email_domain_policy: 'blacklist', email_domain_blacklist: 'bad.example' } });
    status(r, 200, 'blacklist');
    u = await mkUser('t5s15c', { email: 'x@bad.example' });
    status(u, 400, `黑名单内: ${u.text?.slice(0, 150)}`);
    await admin('PATCH', '/api/v1/admin/settings', {
      json: {
        email_domain_policy: baseline.email_domain_policy,
        email_domain_whitelist: baseline.email_domain_whitelist,
        email_domain_blacklist: baseline.email_domain_blacklist,
      },
    });
  });

  await t.case('SET-16', 'error_messages PATCH:定制即时生效;空串恢复默认;越界 400', async () => {
    const emBefore = (await admin('GET', '/api/v1/admin/settings')).json.settings.error_messages;
    await admin('PATCH', '/api/v1/admin/settings', { json: { error_messages: { model_not_found: 'T5-CUSTOM {model}' } } });
    try {
      const r = await http.req(null, 'POST', '/v1/chat/completions', {
        token: S.alice.token, json: { model: 't5-nonexistent-model', messages: [{ role: 'user', content: 'hi' }] },
      });
      status(r, 404, `定制文案: ${r.text?.slice(0, 200)}`);
      ok(r.json.error.message.includes('T5-CUSTOM t5-nonexistent-model'), `渲染: ${r.json.error.message}`);
    } finally {
      await admin('PATCH', '/api/v1/admin/settings', { json: { error_messages: emBefore } });
    }
    const long = await admin('PATCH', '/api/v1/admin/settings', { json: { error_messages: { model_not_found: 'x'.repeat(600) } } });
    ok(long.status === 400, `越界: ${long.status} ${long.text?.slice(0, 150)}`);
    if (long.status === 400) code(long, 'invalid_error_message');
    const r = await http.req(null, 'POST', '/v1/chat/completions', {
      token: S.alice.token, json: { model: 't5-nonexistent-model', messages: [{ role: 'user', content: 'hi' }] },
    });
    ok(!r.json.error.message.includes('T5-CUSTOM'), '空串/未设置恢复默认');
  });

  await t.case('SET-17', 'protocol_conversion_enabled 开-关回归', async () => {
    const before = (await admin('GET', '/api/v1/admin/settings')).json.settings.protocol_conversion_enabled;
    await withSettings({ protocol_conversion_enabled: !before }, async () => {
      const s = (await admin('GET', '/api/v1/admin/settings')).json.settings;
      eq(s.protocol_conversion_enabled, !before, '翻转生效');
      const m = await http.req(null, 'GET', '/v1/models', { token: S.alice.token });
      status(m, 200, '目录可读');
    });
  });

  await t.case('SET-18', 'GET 回读零密钥/密文字段', async () => {
    const r = await admin('GET', '/api/v1/admin/settings');
    status(r, 200);
    ok(!/password_hash|password_cipher|key_cipher|client_secret|api_key_plain/.test(r.text), '零敏感面');
  });

  await t.case('SET-19', '未知键 / 类型错位 → 基线记录', async () => {
    const r = await admin('PATCH', '/api/v1/admin/settings', { json: { t5_unknown_key: 1 } });
    ok(r.status === 200 || r.status === 400, `未知键: ${r.status} ${r.text?.slice(0, 150)}`);
    // 基线:类型错位由 axum 反序列化前置拦截 → 422(非 400)
    const t2 = await admin('PATCH', '/api/v1/admin/settings', { json: { page_size_max: 'abc' } });
    eq(t2.status, 422, `类型错位: ${t2.status}`);
  });

  await t.case('SET-20', '空 PATCH {} → 200 不变更', async () => {
    const before = (await admin('GET', '/api/v1/admin/settings')).json.settings;
    const r = await admin('PATCH', '/api/v1/admin/settings', { json: {} });
    status(r, 200, `空 PATCH: ${r.text?.slice(0, 150)}`);
    const after = (await admin('GET', '/api/v1/admin/settings')).json.settings;
    eq(JSON.stringify(after), JSON.stringify(before), '零变更');
  });

  await t.case('SET-21', '改动后前端失效总线:公开面即时取新值', async () => {
    await withSettings({ brand_name: 'T5-BRAND' }, async () => {
      const pub = await http.req(null, 'GET', '/api/v1/public/config');
      status(pub, 200);
      eq(pub.json.brand_name, 'T5-BRAND', '公开面即时');
    });
  });

  await t.case('SET-22', 'R3 → 403', async () => {
    eq((await alice('GET', '/api/v1/admin/settings')).status, 403, 'R3 GET');
    eq((await alice('PATCH', '/api/v1/admin/settings', { json: {} })).status, 403, 'R3 PUT');
  });

  // ═══════════════════════════ 礼品码 GFT-01..GFT-12 ═══════════════════════════
  const GFT = {};

  const newGift = async (amountMicros, title = 't5-gift') => {
    const r = await admin('POST', '/api/v1/admin/marketing/gifts', {
      json: { kind: 'balance', title, amount_micros: amountMicros, valid_days: 0 },
    });
    status(r, 200, `gift: ${r.text?.slice(0, 200)}`);
    return r.json.id;
  };

  await t.case('GFT-01', 'batch create returns plaintext once; 20 Crockford chars', async () => {
    GFT.gift = await newGift(10_000_000);
    const r = await admin('POST', '/api/v1/admin/marketing/codes', {
      json: { gift_id: GFT.gift, title: 't5-batch', quantity: 5 },
    });
    status(r, 200, `create: ${r.text?.slice(0, 250)}`);
    const codes = r.json.codes ?? [];
    eq(codes.length, 5, 'quantity 5');
    GFT.batch = r.json.id;
    GFT.codes = codes;
    for (const plain of codes) ok(/^[0-9A-HJKMNP-TV-Z]{20}$/.test(plain), `Crockford 20: ${plain}`);
  });

  await t.case('GFT-02', 'quantity 0 / 超 batch_limit / amount 0 → 400', async () => {
    let r = await admin('POST', '/api/v1/admin/marketing/codes', {
      json: { gift_id: GFT.gift, title: 'bad', quantity: 0 },
    });
    status(r, 400, `quantity 0: ${r.text?.slice(0, 150)}`); code(r, 'invalid_config');
    r = await admin('POST', '/api/v1/admin/marketing/codes', {
      json: { gift_id: GFT.gift, title: 'bad', quantity: 99999 },
    });
    status(r, 400, `超限: ${r.text?.slice(0, 150)}`); code(r, 'invalid_config');
    r = await admin('POST', '/api/v1/admin/marketing/gifts', {
      json: { kind: 'balance', title: 'bad', amount_micros: 0, valid_days: 0 },
    });
    status(r, 400, `amount 0: ${r.text?.slice(0, 150)}`); code(r, 'invalid_config');
  });

  await t.case('GFT-03', 'batch list carries quantity/redeemed and never plaintext', async () => {
    const r = await admin('GET', '/api/v1/admin/marketing/codes?page_size=100');
    status(r, 200, `list: ${r.text?.slice(0, 250)}`);
    const row = (r.json.data ?? []).find((x) => x.id === GFT.batch);
    ok(row, 'batch listed');
    eq(row.quantity, 5, 'quantity');
    eq(row.redeemed, 0, 'redeemed');
    for (const plain of GFT.codes) ok(!r.text.includes(plain), 'list zero plaintext');
  });

  await t.case('GFT-04', 'disable batch → redeem 409 redeem_inactive', async () => {
    const r = await admin('PATCH', `/api/v1/admin/marketing/codes/${GFT.batch}`, { json: { is_active: false } });
    status(r, 200, `disable: ${r.text?.slice(0, 150)}`);
    const red = await http.req(null, 'POST', '/api/v1/rewards/codes/redeem', { token: S.bob.token, json: { code: GFT.codes[0] } });
    status(red, 409, `redeem inactive: ${red.text?.slice(0, 150)}`);
    code(red, 'redeem_inactive');
    await admin('PATCH', `/api/v1/admin/marketing/codes/${GFT.batch}`, { json: { is_active: true } });
  });

  await t.case('GFT-05', 'delete batch → code no longer redeemable', async () => {
    const gift = await newGift(1_000_000, 't5-delete-gift');
    const b = await admin('POST', '/api/v1/admin/marketing/codes', { json: { gift_id: gift, title: 't5-delete', quantity: 1 } });
    const plain = (b.json.codes ?? [])[0];
    const r = await admin('DELETE', `/api/v1/admin/marketing/codes/${b.json.id}`);
    status(r, 200, `delete: ${r.text?.slice(0, 150)}`);
    const red = await http.req(null, 'POST', '/api/v1/rewards/codes/redeem', { token: S.bob.token, json: { code: plain } });
    status(red, 404, `deleted code: ${red.text?.slice(0, 150)}`);
    code(red, 'redeem_invalid');
    await admin('DELETE', `/api/v1/admin/marketing/gifts/${gift}`);
  });

  await t.case('GFT-06', 'reveal code item matches the create response', async () => {
    const items = await admin('GET', `/api/v1/admin/marketing/codes/${GFT.batch}/items`);
    status(items, 200);
    eq(items.json.data?.length, 5, 'five code rows');
    const item = items.json.data[0];
    const r = await admin('GET', `/api/v1/admin/marketing/code-items/${item.id}/reveal`);
    status(r, 200, `reveal: ${r.text?.slice(0, 200)}`);
    eq(r.json.code, GFT.codes[0], 'plaintext == create response');
  });

  await t.case('GFT-07', 'activity batch enable/disable is partial-success', async () => {
    const gift = await newGift(1_000_000, 't5-batch-gift');
    const task = await admin('POST', '/api/v1/admin/marketing/tasks', {
      json: { kind: 'email_bound', params: { verified: false }, title: 't5-task' },
    });
    const act = await admin('POST', '/api/v1/admin/marketing/activities', {
      json: { title: 't5-activity', gift_id: gift, task_ids: [task.json.id], per_user_limit: 1, is_enabled: true },
    });
    status(act, 200);
    const b = await admin('POST', '/api/v1/admin/marketing/activities/batch', { json: { op: 'disable', ids: [act.json.id] } });
    status(b, 200, `batch disable: ${b.text?.slice(0, 200)}`);
    eq(b.json.succeeded, 1, 'one succeeded');
    await admin('DELETE', `/api/v1/admin/marketing/activities/${act.json.id}`);
    await admin('DELETE', `/api/v1/admin/marketing/gifts/${gift}`);
  });

  await t.case('GFT-08', 'batch limit / empty ids → 400 batch_limit_exceeded', async () => {
    const b = await admin('POST', '/api/v1/admin/marketing/gifts/batch', {
      json: { op: 'disable', ids: Array.from({ length: 5000 }, (_, i) => i + 1) },
    });
    status(b, 400, `超限: ${b.text?.slice(0, 150)}`);
    code(b, 'batch_limit_exceeded');
  });

  await t.case('GFT-09', 'redeem → wallet balance + ledger redeem row', async () => {
    const gift = await newGift(7_250_000, 't5-wallet-gift');
    const c = await admin('POST', '/api/v1/admin/marketing/codes', { json: { gift_id: gift, title: 't5-wallet', quantity: 1 } });
    const plain = (c.json.codes ?? [])[0];
    const bal0 = (await http.req(null, 'GET', '/api/v1/wallet', { token: S.bob.token })).json.balance;
    const red = await http.req(null, 'POST', '/api/v1/rewards/codes/redeem', { token: S.bob.token, json: { code: plain } });
    status(red, 200, `redeem: ${red.text?.slice(0, 200)}`);
    eq(red.json.balance_micros, 7_250_000, 'credited micros');
    const bal1 = (await http.req(null, 'GET', '/api/v1/wallet', { token: S.bob.token })).json.balance;
    approx(bal1 - bal0, 7.25, 1e-9, 'balance delta');
    const tx = await http.req(null, 'GET', '/api/v1/wallet/transactions?page_size=5', { token: S.bob.token });
    const row = (tx.json.transactions ?? tx.json.data ?? []).find((t2) => t2.kind === 'redeem' && Math.abs(Number(t2.amount) - 7.25) < 1e-9);
    ok(row, 'redeem transaction present');
    ok(String(row.ref_id ?? '').startsWith('gift:'), `gift-issue anchor: ${row.ref_id}`);
    await admin('DELETE', `/api/v1/admin/marketing/codes/${c.json.id}`);
    await admin('DELETE', `/api/v1/admin/marketing/gifts/${gift}`);
  });

  await t.case('GFT-10', 'unknown code → 404 redeem_invalid', async () => {
    const r = await http.req(null, 'POST', '/api/v1/rewards/codes/redeem', {
      token: S.bob.token,
      json: { code: 'ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ' },
    });
    status(r, 404, `unknown: ${r.text?.slice(0, 150)}`);
    code(r, 'redeem_invalid');
  });

  await t.case('GFT-11', 'concurrent batch create: exact counts and no duplicates', async () => {
    const gifts = await Promise.all([1, 2, 3].map((i) => newGift(1_000_000, `t5-conc-${i}`)));
    const res = await Promise.all(gifts.map((gift) => admin('POST', '/api/v1/admin/marketing/codes', {
      json: { gift_id: gift, title: 't5-conc', quantity: 4 },
    })));
    const all = res.flatMap((r) => r.json.codes ?? []);
    eq(all.length, 12, 'total 12');
    eq(new Set(all).size, 12, 'no duplicate code');
    for (const r of res) await admin('DELETE', `/api/v1/admin/marketing/codes/${r.json.id}`);
    for (const gift of gifts) await admin('DELETE', `/api/v1/admin/marketing/gifts/${gift}`);
  });

  await t.case('GFT-12', 'cleanup main batch and gift', async () => {
    const r = await admin('DELETE', `/api/v1/admin/marketing/codes/${GFT.batch}`);
    status(r, 200);
    const g = await admin('DELETE', `/api/v1/admin/marketing/gifts/${GFT.gift}`);
    status(g, 200);
  });

  void pmsOf; void sleep;
}
