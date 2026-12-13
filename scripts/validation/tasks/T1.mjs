//! T1 — 身份与会话域(34 条)。
import { ok, eq, status, code, sleep, signJwt } from '../lib/util.mjs';

export const meta = { id: 'T1', title: '身份与会话' };
const P = 'User#12345';

export async function run(ctx) {
  const { http, seed: S, t, jwtSecret, smtp, mockBase } = ctx;
  const admin = (m, p2, o = {}) => http.req(null, m, p2, { ...o, token: S.admin });
  const base = S.settingsBaseline;
  const setS = async (json) => admin('PATCH', '/api/v1/admin/settings', { json });
  // withSettings:用例内翻转 settings,失败也保证复归基线(防用例间污染)
  const withSettings = async (patch, fn) => {
    await setS(patch);
    try {
      await fn();
    } finally {
      const restore = {};
      for (const k of Object.keys(patch)) restore[k] = base[k] ?? '';
      if (patch.error_messages) restore.error_messages = Object.fromEntries(Object.keys(patch.error_messages).map((k) => [k, '']));
      await setS(restore);
    }
  };
  const reg = (username, email) => http.req(null, 'POST', '/api/v1/auth/register', { json: email === undefined ? { username, password: P } : { username, password: P, email } });
  const login = (u, p = P) => http.req(null, 'POST', '/api/v1/auth/login', { json: { username: u, password: p } });
  const waitCode = async (email, len = 6, timeout = 45000) => {
    const dl = Date.now() + timeout;
    while (Date.now() < dl) {
      const c = smtp.constructor.extractCode(smtp.lastTo(email), len);
      if (c) return c;
      await sleep(400);
    }
    throw new Error(`no mail code to ${email}`);
  };
  const mkUser = async (username, email) => {
    const cr = await admin('POST', '/api/v1/admin/users', { json: { username, password: P, email } });
    ok(cr.status === 201, `mkUser ${username}: ${cr.status} ${JSON.stringify(cr.json).slice(0, 150)}`);
    return cr.json.user.id;
  };

  await t.case('AUTH-01', '注册正例(缺省态,免验证)', async () => {
    const r = await reg('ta001', 'ta001@example.com');
    status(r, 201);
    eq(r.json.email_verification_required, false, 'verification flag');
    ok(r.json.user?.id && !JSON.stringify(r.json).includes('password_hash'), 'UserPublic 零密码面');
  });

  await t.case('AUTH-02', '首用户成管 + register 安全事件', async () => {
    eq(S.adminMe.user.is_initial_admin, true, 'is_initial_admin');
    eq(S.adminMe.user.is_admin, true, 'is_admin');
    const ev = await admin('GET', `/api/v1/admin/users/${S.adminMe.user.id}/auth-events`);
    status(ev, 200);
    ok(JSON.stringify(ev.json).includes('register'), 'auth_events register');
  });

  await t.case('AUTH-03', 'registration_enabled=false → 403', async () => {
    await withSettings({ registration_enabled: false }, async () => {
      const r = await reg('tc001', 'tc001@example.com');
      status(r, 403); code(r, 'registration_disabled');
      const pc = await http.req(null, 'GET', '/api/v1/public/config');
      eq(pc.json.registration_enabled, false, 'public config sync');
    });
  });

  await t.case('AUTH-04', 'username 策略九键边界', async () => {
    await withSettings({ username_charset: 'alnum_underscore', username_min_length: 5 }, async () => {
      ok((await reg('us_er1', 'us1@example.com')).status === 201, 'underscore ok');
      let r = await reg('us-er2', 'us2@example.com');
      status(r, 400); code(r, 'invalid_username');
      r = await reg('us3', 'us3@example.com');
      status(r, 400, 'below min');
      r = await reg('us_er1', 'us1x@example.com');
      status(r, 409, 'dup after policy');
    });
  });

  await t.case('AUTH-05', 'password 策略边界', async () => {
    await withSettings({ password_require_symbol: true }, async () => {
      const r = await reg('tp001', 'tp001@example.com');
      ok(r.status === 201, `symbol ok (User#12345): ${r.text?.slice(0, 120)}`);
    });
    await withSettings({ password_max_length: 8 }, async () => {
      const r = await reg('tp002', 'tp002@example.com');
      status(r, 400); code(r, 'invalid_password', 'len>max');
    });
  });

  await t.case('AUTH-06', 'email_enabled 三态(必填/忽略)', async () => {
    await withSettings({ email_enabled: false }, async () => {
      const r = await reg('te001', 'te001@example.com');
      status(r, 201);
      const me = await admin('GET', `/api/v1/admin/users/${r.json.user.id}`);
      eq(me.json.user.email ?? null, null, 'email ignored → NULL');
    });
    const r = await reg('te002');
    status(r, 400); code(r, 'email_required');
  });

  await t.case('AUTH-07', '邮箱准入四码', async () => {
    let r = await reg('td001', 'not-an-email');
    status(r, 400); code(r, 'invalid_email');
    await withSettings({ email_domain_policy: 'whitelist', email_domain_whitelist: 'good.dev' }, async () => {
      let r2 = await reg('td002', 'a@bad.com');
      status(r2, 400); code(r2, 'email_domain_not_allowed');
      r2 = await reg('td003', 'a@good.dev');
      status(r2, 201);
    });
    await withSettings({ email_domain_policy: 'blacklist', email_domain_blacklist: 'bad.dev' }, async () => {
      const r2 = await reg('td004', 'a@bad.dev');
      status(r2, 400); code(r2, 'email_domain_not_allowed');
    });
    const r3 = await reg('td005', 'x@mailinator.com');
    status(r3, 400); code(r3, 'email_disposable_not_allowed');
    await withSettings({ email_reject_aliases: true }, async () => {
      const r2 = await reg('td006', 'u+tag@good.dev');
      status(r2, 400); code(r2, 'email_alias_not_allowed');
    });
  });

  await t.case('AUTH-08', '重名/占箱/保留名(大小写变体)', async () => {
    let r = await reg('alice', 'dup1@example.com');
    status(r, 409); code(r, 'username_taken');
    r = await reg('tu001', 'alice@example.com');
    status(r, 409); code(r, 'email_taken');
    r = await reg('steam', 'steam1@example.com');
    status(r, 409); code(r, 'username_reserved');
    r = await reg('STEAM', 'steam2@example.com');
    status(r, 409, 'NOCASE variant');
  });

  await t.case('AUTH-09', '登录(用户名/邮箱标识)+ last_login 快照', async () => {
    let r = await login('ta001');
    status(r, 200);
    ok(r.json.access_token && r.json.refresh_token && r.json.token_type === 'bearer', 'token pair');
    r = await login('ta001@example.com');
    status(r, 200, 'email identifier');
    const me = await http.req(null, 'GET', '/api/v1/auth/me', { token: r.json.access_token });
    ok(me.json.user.last_login_at && me.json.user.last_login_ip, 'last_login snapshot');
  });

  await t.case('AUTH-10', '未知账号 vs 错密码(同文案 + 均有 argon2 耗时)', async () => {
    const t0 = Date.now();
    let r = await login('nobody-t1');
    const msUnknown = Date.now() - t0;
    status(r, 401); code(r, 'invalid_credentials');
    const t1 = Date.now();
    r = await login('ta001', 'Wrong#9999');
    status(r, 401); code(r, 'invalid_credentials');
    eq(r.json.error.message, 'Invalid username or password.', 'same message');
    ok(msUnknown > 20, `unknown path runs dummy argon2 (${msUnknown}ms)`);
  });

  await t.case('AUTH-11', 'login_password_enabled=false(非 admin 拒/admin 豁免)', async () => {
    await withSettings({ login_password_enabled: false }, async () => {
      const r = await login('ta001');
      status(r, 403); code(r, 'login_disabled');
      ok((await login('valadm', 'Admin#12345')).status === 200, 'admin exempt');
    });
  });

  await t.case('AUTH-12', '停用用户:login 403 / refresh 401(基线不对称)', async () => {
    const uid = await mkUser('tdis1', 'tdis1@example.com');
    const lg = await login('tdis1');
    status(lg, 200);
    await admin('PATCH', `/api/v1/admin/users/${uid}/status`, { json: { is_active: false } });
    let r = await login('tdis1');
    status(r, 403); code(r, 'account_disabled');
    r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: lg.json.refresh_token } });
    // 基线:停用即 bump token_version(E096 语义)→ ver 失配先命中 session_revoked;
    // account_disabled 仅在 ver 尚未失配时可达。两码皆 401 拒绝。
    status(r, 401); code(r, 'session_revoked', `refresh after disable: ${r.text?.slice(0, 120)}`);
    await admin('PATCH', `/api/v1/admin/users/${uid}/status`, { json: { is_active: true } });
  });

  await t.case('AUTH-13', '邮箱门只在登录判定:撤销验证后 refresh 仍续签', async () => {
    await withSettings({ email_verification_enabled: true }, async () => {
      const uid = await mkUser('tnv01', 'tnv01@example.com');
      const lg = await login('tnv01');
      status(lg, 200, 'verified login 200');
      const rt = lg.json.refresh_token;
      // 会话已建立后再撤销验证(邮箱门只看登录时点,不复查存量会话)。
      let r = await admin('PATCH', `/api/v1/admin/users/${uid}`, { json: { email_verified: false } });
      status(r, 200, `revoke verification: ${r.text?.slice(0, 150)}`);
      r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: rt } });
      status(r, 200, `refresh 续签 200 (got ${r.status} ${r.text?.slice(0, 120)})`);
      ok(r.json.access_token, '续签出对');
      r = await login('tnv01');
      status(r, 403); code(r, 'email_not_verified');
    });
  });

  await t.case('AUTH-14', 'refresh 轮换正例', async () => {
    const lg = await login('ta001');
    status(lg, 200);
    const r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: lg.json.refresh_token } });
    status(r, 200);
    ok(r.json.access_token && r.json.refresh_token !== lg.json.refresh_token, 'new pair rotated');
  });

  await t.case('AUTH-15', 'refresh 并发宽限 30s;超出后重放吊销会话', async () => {
    const lg = await login('ta001');
    const rt = lg.json.refresh_token;
    const first = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: rt } });
    status(first, 200);
    const fresh = first.json.refresh_token;
    // 多标签/多端同刷:轮换后 30s 内旧 jti 仍可换一对,不吊销会话。
    let r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: rt } });
    status(r, 200, '宽限内并发刷新 200'); ok(r.json.access_token, '宽限内出对');
    // 超出宽限的旧 jti = 盗用信号 ⇒ 整会话吊销(轮换出的新 token 同失效)。
    await sleep(31_000);
    r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: rt } });
    status(r, 401); code(r, 'session_revoked');
    r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: fresh } });
    status(r, 401, '会话已吊销,轮换后的新 token 同样失效'); code(r, 'session_revoked');
  });

  await t.case('AUTH-16', 'refresh 过期(leeway 窗口内 expired / 深度过期 invalid 基线)', async () => {
    const now = Math.floor(Date.now() / 1000);
    const lg = await login('ta001');
    status(lg, 200);
    const p = JSON.parse(Buffer.from(lg.json.refresh_token.split('.')[1], 'base64url').toString('utf8'));
    ok(p.sid && p.jti, 'refresh 携带 sid/jti');
    const sign = (over) => signJwt({ sub: p.sub, ver: p.ver, sid: p.sid, jti: p.jti, iss: 'hermes-router-refresh', aud: 'hermes-router', ...over }, jwtSecret);
    // exp 在 60s leeway 窗口内(30s 前)→ decode 通过 → 显式检查 → refresh_expired
    let r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: sign({ iat: now - 120, exp: now - 30 }) } });
    status(r, 401); code(r, 'refresh_expired', `got ${r.text?.slice(0, 120)}`);
    // 深度过期(> leeway)→ decode 直接拒 → refresh_invalid(基线)
    r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: sign({ iat: now - 3600, exp: now - 1800 }) } });
    status(r, 401); code(r, 'refresh_invalid', 'deep-expired baseline');
    r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: sign({ iss: 'evil', iat: now, exp: now + 600 }) } });
    status(r, 401); code(r, 'refresh_invalid');
    r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: 'garbage.token.here' } });
    status(r, 401); code(r, 'refresh_invalid');
  });

  await t.case('AUTH-17', 'ver 快照:改密后 refresh → session_revoked', async () => {
    const uid = await mkUser('tver1', 'tver1@example.com');
    const lg = await login('tver1');
    await admin('PATCH', `/api/v1/admin/users/${uid}/password`, { json: { password: P } });
    const r = await http.req(null, 'POST', '/api/v1/auth/refresh', { json: { refresh_token: lg.json.refresh_token } });
    status(r, 401); code(r, 'session_revoked');
  });

  await t.case('AUTH-18', '链接式验证退役哨兵', async () => {
    const r = await http.req(null, 'GET', '/api/v1/auth/verify?token=anything');
    status(r, 404); code(r, 'invalid_token');
  });

  await t.case('AUTH-19', '验证码正例:发码→验证→登录(经 SMTP 收件池)', async () => {
    await withSettings({ email_verification_enabled: true }, async () => {
      const r = await reg('tb001', 'tb001@example.com');
      status(r, 201);
      eq(r.json.email_verification_required, true, 'flag on');
      let lg = await login('tb001');
      status(lg, 403); code(lg, 'email_not_verified');
      const c = await waitCode('tb001@example.com');
      const v = await http.req(null, 'POST', '/api/v1/auth/email/verify', { json: { username_or_email: 'tb001', code: c } });
      status(v, 200);
      eq(v.json.verified, true, 'verified');
      lg = await login('tb001');
      status(lg, 200, 'login after verify');
    });
  });

  await t.case('AUTH-20', '码消费边界:attempts 耗尽 / 过期', async () => {
    await withSettings({ email_verification_enabled: true, verification_max_attempts: 3 }, async () => {
      await reg('tw001', 'tw001@example.com');
      const good = await waitCode('tw001@example.com');
      for (let i = 0; i < 3; i++) {
        const r = await http.req(null, 'POST', '/api/v1/auth/email/verify', { json: { username_or_email: 'tw001', code: '000000' } });
        status(r, 400);
      }
      const r = await http.req(null, 'POST', '/api/v1/auth/email/verify', { json: { username_or_email: 'tw001', code: good } });
      status(r, 400); code(r, 'invalid_code', 'code deleted after attempts exhausted');
    });
    await withSettings({ email_verification_enabled: true, verification_code_ttl_secs: 60 }, async () => {
      await reg('tx001', 'tx001@example.com');
      await sleep(61000);
      const c = await waitCode('tx001@example.com');
      const e = await http.req(null, 'POST', '/api/v1/auth/email/verify', { json: { username_or_email: 'tx001', code: c } });
      status(e, 400); code(e, 'code_expired');
    });
  });

  await t.case('AUTH-21', '无邮箱账号 verify → 400 email_not_bound', async () => {
    const uid = await mkUser('tne01', 'tne01@example.com');
    await admin('PATCH', `/api/v1/admin/users/${uid}`, { json: { email: null } });
    const r = await http.req(null, 'POST', '/api/v1/auth/email/verify', { json: { username_or_email: 'tne01', code: '123456' } });
    status(r, 400); code(r, 'email_not_bound');
  });

  await t.case('AUTH-22', 'resend 防枚举恒 202(不存在/已验证/无邮箱)', async () => {
    for (const u of ['nobody-t1', 'ta001', 'tne01']) {
      const r = await http.req(null, 'POST', '/api/v1/auth/resend-verification', { json: { username: u } });
      status(r, 202, u);
      eq(r.json.accepted, true, 'accepted');
    }
  });

  await t.case('AUTH-23', '重发限频与每日上限 → 429 email_resend_limited', async () => {
    await withSettings({ email_verification_enabled: true, verification_resend_interval_secs: 10 }, async () => {
      await reg('tr001', 'tr001@example.com');
      await sleep(10500);
      let r = await http.req(null, 'POST', '/api/v1/auth/resend-verification', { json: { username: 'tr001' } });
      status(r, 202, 'first resend ok');
      r = await http.req(null, 'POST', '/api/v1/auth/resend-verification', { json: { username: 'tr001' } });
      status(r, 429); code(r, 'email_resend_limited');
    });
    await withSettings({ email_verification_enabled: true, verification_daily_limit: 1 }, async () => {
      await reg('tr002', 'tr002@example.com');
      const r = await http.req(null, 'POST', '/api/v1/auth/resend-verification', { json: { username: 'tr002' } });
      status(r, 429, 'daily limit hit');
    });
  });

  await t.case('AUTH-24', '两步换绑正例(target 绑定)', async () => {
    const r = await http.req(null, 'POST', '/api/v1/auth/email/change', { token: S.alice.token, json: { new_email: 'alice-new@example.com', current_password: P } });
    status(r, 202, `change step1: ${r.text?.slice(0, 120)}`);
    const c = await waitCode('alice-new@example.com');
    const cf = await http.req(null, 'POST', '/api/v1/auth/email/change/confirm', { token: S.alice.token, json: { new_email: 'alice-new@example.com', code: c } });
    status(cf, 200);
    eq(cf.json.email, 'alice-new@example.com', 'email updated');
  });

  await t.case('AUTH-25', '换绑负例:错密/同值/占箱', async () => {
    let r = await http.req(null, 'POST', '/api/v1/auth/email/change', { token: S.alice.token, json: { new_email: 'x1@example.com', current_password: 'Wrong#9999' } });
    status(r, 401); code(r, 'invalid_credentials');
    r = await http.req(null, 'POST', '/api/v1/auth/email/change', { token: S.alice.token, json: { new_email: 'alice-new@example.com', current_password: P } });
    status(r, 400); code(r, 'invalid_email', 'same value');
    r = await http.req(null, 'POST', '/api/v1/auth/email/change', { token: S.bob.token, json: { new_email: 'alice-new@example.com', current_password: P } });
    status(r, 409); code(r, 'email_taken');
  });

  await t.case('AUTH-26', 'A 码改 B 拒绝 + 竞态占箱 409 email_conflict', async () => {
    await withSettings({ verification_resend_interval_secs: 10 }, async () => {
      await sleep(10500); // 与 AUTH-24 的 rebind 发码拉开重发间隔
      let r = await http.req(null, 'POST', '/api/v1/auth/email/change', { token: S.alice.token, json: { new_email: 'shared@example.com', current_password: P } });
      status(r, 202, `alice change step1: ${r.text?.slice(0, 120)}`);
      const stolen = await waitCode('shared@example.com');
      const stolenMail = smtp.lastTo('shared@example.com')?.data;
      const rb = await http.req(null, 'POST', '/api/v1/auth/email/change', { token: S.bob.token, json: { new_email: 'shared@example.com', current_password: P } });
      status(rb, 202, `bob change step1: ${rb.text?.slice(0, 120)}`);
      // 等 bob 自己的码(与 alice 的码同址投递,需区分新旧信件)
      let cb = null;
      const dl = Date.now() + 45000;
      while (Date.now() < dl) {
        const m = smtp.lastTo('shared@example.com');
        if (m && m.data !== stolenMail) { cb = smtp.constructor.extractCode(m); break; }
        await sleep(400);
      }
      ok(cb, 'bob code arrived');
      const cf = await http.req(null, 'POST', '/api/v1/auth/email/change/confirm', { token: S.bob.token, json: { new_email: 'shared@example.com', code: cb } });
      status(cf, 200, 'bob wins');
      const r2 = await http.req(null, 'POST', '/api/v1/auth/email/change/confirm', { token: S.alice.token, json: { new_email: 'shared@example.com', code: stolen } });
      status(r2, 409); code(r2, 'email_conflict');
      const r3 = await http.req(null, 'POST', '/api/v1/auth/email/change/confirm', { token: S.alice.token, json: { new_email: 'other@example.com', code: stolen } });
      status(r3, 400); code(r3, 'invalid_code', 'target mismatch');
    });
  });

  await t.case('AUTH-27', '忘记密码两步 + bump 全端登出', async () => {
    await mkUser('trst1', 'trst1@example.com');
    const lg = await login('trst1');
    status(lg, 200);
    const oldAccess = lg.json.access_token;
    const r = await http.req(null, 'POST', '/api/v1/auth/password/reset', { json: { username_or_email: 'trst1@example.com' } });
    status(r, 202);
    const c = await waitCode('trst1@example.com');
    const cf = await http.req(null, 'POST', '/api/v1/auth/password/reset/confirm', { json: { username_or_email: 'trst1', code: c, new_password: 'Reset#1234' } });
    status(cf, 200, `confirm: ${cf.text?.slice(0, 150)}`);
    ok((await login('trst1', P)).status === 401, 'old password dead');
    const nl = await login('trst1', 'Reset#1234');
    status(nl, 200, `new password: ${nl.text?.slice(0, 150)}`);
    const me = await http.req(null, 'GET', '/api/v1/auth/me', { token: oldAccess });
    status(me, 401, 'old access revoked by bump');
  });

  await t.case('AUTH-28', '弱新密码不烧码', async () => {
    await mkUser('tw101', 'tw101@example.com');
    await http.req(null, 'POST', '/api/v1/auth/password/reset', { json: { username_or_email: 'tw101' } });
    const c = await waitCode('tw101@example.com');
    let r = await http.req(null, 'POST', '/api/v1/auth/password/reset/confirm', { json: { username_or_email: 'tw101', code: c, new_password: 'short' } });
    status(r, 400); code(r, 'invalid_password');
    r = await http.req(null, 'POST', '/api/v1/auth/password/reset/confirm', { json: { username_or_email: 'tw101', code: c, new_password: 'Reuse#1234' } });
    status(r, 200, 'code not burned by failed attempt');
  });

  await t.case('AUTH-29', 'admin 不在自助重置范围(202 但不发码不改密)', async () => {
    const before = smtp.messages.length;
    const r = await http.req(null, 'POST', '/api/v1/auth/password/reset', { json: { username_or_email: 'valadm' } });
    status(r, 202);
    await sleep(2000);
    eq(smtp.messages.length, before, 'no mail sent');
    ok((await login('valadm', 'Admin#12345')).status === 200, 'admin password unchanged');
  });

  await t.case('AUTH-30', '自助改名:正例/保留名/占用/错密;改名不掉线', async () => {
    let r = await http.req(null, 'PATCH', '/api/v1/auth/username', { token: S.alice.token, json: { username: 'alice2', current_password: P } });
    status(r, 200, `rename: ${r.text?.slice(0, 150)}`);
    r = await http.req(null, 'GET', '/api/v1/auth/me', { token: S.alice.token });
    status(r, 200, 'old token survives rename');
    const lg = await login('alice2');
    status(lg, 200, `login by new name: ${lg.text?.slice(0, 150)}`);
    r = await http.req(null, 'PATCH', '/api/v1/auth/username', { token: S.alice.token, json: { username: 'steam', current_password: P } });
    status(r, 409); code(r, 'username_reserved');
    r = await http.req(null, 'PATCH', '/api/v1/auth/username', { token: S.alice.token, json: { username: 'bobby', current_password: P } });
    status(r, 409); code(r, 'username_taken');
    r = await http.req(null, 'PATCH', '/api/v1/auth/username', { token: S.alice.token, json: { username: 'alice3', current_password: 'Wrong#9999' } });
    status(r, 401);
  });

  await t.case('AUTH-31', '自助改密:bump 全端登出', async () => {
    const lg = await login('alice2');
    status(lg, 200);
    const oldAccess = lg.json.access_token;
    const r = await http.req(null, 'PATCH', '/api/v1/auth/password', { token: oldAccess, json: { current_password: P, new_password: 'Alice#9999' } });
    status(r, 200);
    ok((await http.req(null, 'GET', '/api/v1/auth/me', { token: oldAccess })).status === 401, 'old access dead');
    const nl = await login('alice2', 'Alice#9999');
    status(nl, 200, 'new password works');
    // AUTH-30 已把**种子 alice** 改名为 alice2(同一主体),故此处同步令牌供
    // AUTH-32 续用;任务收尾统一复位身份(见 restoreSeedIdentity)。
    S.alice.token = nl.json.access_token;
  });

  await t.case('AUTH-32', 'OAuth 全链:绑定/清单/解绑/最后通道守卫', async () => {
    await admin('POST', '/api/v1/admin/oauth-providers', { json: { provider: 'mocklink', display_name: 'MockLink', client_id: 'cl', client_secret: 'cs', config: { authorize_url: mockBase + '/oauth/authorize', token_url: mockBase + '/oauth/token', userinfo_url: mockBase + '/oauth/userinfo' }, is_enabled: true } });
    let r = await http.req('alink', 'POST', '/api/v1/auth/oauth/mocklink/link/start', { token: S.alice.token, json: { current_password: 'Alice#9999' } });
    status(r, 200, `link start: ${r.text?.slice(0, 150)}`);
    const state = new URL(r.json.authorize_url).searchParams.get('state');
    r = await http.req('alink', 'POST', '/api/v1/auth/oauth/mocklink/callback', { token: S.alice.token, json: { code: 'x', state } });
    status(r, 200, `link callback: ${r.text?.slice(0, 150)}`);
    r = await http.req(null, 'GET', '/api/v1/auth/oauth/identities', { token: S.alice.token });
    status(r, 200);
    ok(JSON.stringify(r.json).includes('mocklink'), 'identity listed');
    // 解绑总闸出厂**关闭**(settings.rs:73 oauth_unbind_enabled;OBSIDIAN_V2 要求⑩
    // 「管理员本人不豁免」)⇒ 前置显式开闸,finally 复位(同仓 oauth.rs:2164/2229 既定法)。
    await admin('PATCH', '/api/v1/admin/settings', { json: { oauth_unbind_enabled: true } });
    try {
      r = await http.req(null, 'DELETE', '/api/v1/auth/oauth/mocklink', { token: S.alice.token });
      status(r, 200, `unbind ok (has password): ${r.text?.slice(0, 150)}`);
      r = await http.req(null, 'DELETE', '/api/v1/auth/oauth/mockidp', { token: S.r6.token });
      status(r, 409); code(r, 'oauth_last_auth_method', 'r6 has no password');
    } finally {
      await admin('PATCH', '/api/v1/admin/settings', { json: { oauth_unbind_enabled: false } });
    }
  });

  await t.case('AUTH-33', 'state 三段 cookie/重放/跨提供方/裸 nonce', async () => {
    const jar = 'st1';
    let r = await http.req(jar, 'POST', '/api/v1/auth/oauth/mockidp/start', { json: {} });
    status(r, 200);
    const st = new URL(r.json.authorize_url).searchParams.get('state');
    r = await http.req(jar, 'POST', '/api/v1/auth/oauth/mockidp/callback', { json: { code: 'x', state: st } });
    status(r, 200, 'login via oauth');
    ok(!http.cookieHeader(jar)?.includes('tr_oauth='), 'cookie cleared after success');
    r = await http.req(jar, 'POST', '/api/v1/auth/oauth/mockidp/callback', { json: { code: 'x', state: st } });
    status(r, 401); code(r, 'oauth_state_invalid', 'replay');
    await admin('POST', '/api/v1/admin/oauth-providers', { json: { provider: 'mockidp2', display_name: 'MockIDP2', client_id: 'c2', client_secret: 's2', config: { authorize_url: mockBase + '/oauth/authorize', token_url: mockBase + '/oauth/token', userinfo_url: mockBase + '/oauth/userinfo' }, is_enabled: true } });
    // TUNGSTEN_V1 D4:cookie = `sha256(state)` **单枚不透明引用**(oauth.rs:423-431),
    // provider/mode/PKCE/TTL 的权威值全在 `oauth_states` 行;回调侧按
    // `constant_time_eq(cookie_ref, sha256(state))` + 行内 provider 绑定裁决
    // (oauth.rs:432-441)。跨提供方用例改为「mockidp 的 state 打 mockidp2 回调」。
    const jar2 = 'st2';
    const st2 = await http.req(jar2, 'POST', '/api/v1/auth/oauth/mockidp/start', { json: {} });
    status(st2, 200, 'start (provider mismatch probe)');
    const state2 = new URL(st2.json.authorize_url).searchParams.get('state');
    const cookieVal = http.jar(jar2).get('tr_oauth');
    ok(cookieVal && /^[0-9a-f]{64}$/.test(cookieVal), `cookie = sha256(state) 单枚引用: ${cookieVal}`);
    r = await http.req(jar2, 'POST', '/api/v1/auth/oauth/mockidp2/callback', { json: { code: 'x', state: state2 } });
    status(r, 401); code(r, 'oauth_state_invalid', 'provider mismatch');
    r = await http.req('st3', 'POST', '/api/v1/auth/oauth/mockidp/callback', { json: { code: 'x', state: 'deadbeef01' } });
    status(r, 401); code(r, 'oauth_state_invalid', 'bare nonce');
  });

  await t.case('AUTH-34', 'auth 面 per-IP 节流 + 文案热改(error_messages.auth_rate_limit)+ Retry-After', async () => {
    await withSettings({ auth_rate_limit_rpm: 3, error_messages: { auth_rate_limit: 'CUSTOM-AUTH-429 wait {seconds}s' } }, async () => {
      await sleep(62000); // 清窗
      let last;
      for (let i = 0; i < 3; i++) last = await login('ta001', 'Wrong#9999');
      status(last, 401, 'first 3 within rpm');
      const r = await login('ta001', 'Wrong#9999');
      status(r, 429);
      code(r, 'rate_limit_exceeded');
      ok(r.headers.get('retry-after'), 'Retry-After present');
      ok(r.json.error.message.includes('CUSTOM-AUTH-429'), `文案热改: ${r.json.error.message}`);
    });
  });

  await restoreSeedIdentity(ctx);
}

/**
 * 任务收尾复位:把种子 alice 的身份/口令还原为契约态。
 *
 * 动机(G6 单轮耦合实测):AUTH-30 会把**种子 alice** 改名为 `alice2`、AUTH-31 改其
 * 口令为 `Alice#9999`。若不复位,后续任务(T2+)与 harness 的角色令牌重取全部以
 * 失效身份运行 —— 单任务档看不出,单轮全量档必然暴露。
 */
async function restoreSeedIdentity(ctx) {
  const { http, seed: S } = ctx;
  const P0 = 'User#12345';
  const PN = 'Alice#9999';
  let tok = null;
  const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'alice2', password: PN } });
  if (lg.status === 200) {
    tok = lg.json.access_token;
  } else {
    const l2 = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'alice', password: P0 } });
    if (l2.status === 200) return; // 已是契约态,无需复位
  }
  if (!tok) return;
  await http.req(null, 'PATCH', '/api/v1/auth/username', { token: tok, json: { username: 'alice', current_password: PN } });
  await http.req(null, 'PATCH', '/api/v1/auth/password', { token: tok, json: { current_password: PN, new_password: P0 } });
  const back = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'alice', password: P0 } });
  if (back.status === 200) S.alice.token = back.json.access_token;
  else console.warn(`[T1] seed identity restore failed: ${back.status}`);
}
