//! PROBE — 证据收集(X-02 过期令牌 / X-05 403 形态 / X-07 404 形态)。证据任务,不入门禁。
import { ok, status } from '../lib/util.mjs';

export const meta = { id: 'PROBE', title: '证据收集' };
export async function run(ctx) {
  const { http, seed: S, t } = ctx;

  await t.case('P1', 'X-05 403 形态证据', async () => {
    const r = await http.req(null, 'GET', '/api/v1/admin/users', { token: S.alice.token });
    console.log('X-05 body:', r.text?.slice(0, 300));
  });

  await t.case('P2', 'X-07 404 形态证据', async () => {
    let r = await http.req(null, 'GET', '/api/v1/admin/users/999999', { token: S.admin });
    console.log('X-07 id=999999:', r.status, r.text?.slice(0, 300));
    r = await http.req(null, 'GET', '/api/v1/admin/users/not-a-uuid', { token: S.admin });
    console.log('X-07 id=notauuid:', r.status, r.text?.slice(0, 300));
  });

  await t.case('P3', 'X-02 JWT TTL 证据', async () => {
    let r = await http.req(null, 'PATCH', '/api/v1/admin/settings', { token: S.admin, json: { jwt_access_ttl_secs: 60 } });
    console.log('PUT ttl:', r.status, JSON.stringify((r.json?.settings ?? r.json)?.jwt_access_ttl_secs));
    r = await http.req(null, 'GET', '/api/v1/admin/settings', { token: S.admin });
    console.log('GET ttl:', (r.json?.settings ?? r.json)?.jwt_access_ttl_secs);
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'valadm', password: 'Admin#12345' } });
    const tok = lg.json.access_token;
    const payload = JSON.parse(Buffer.from(tok.split('.')[1], 'base64url').toString());
    console.log('jwt payload:', JSON.stringify(payload), 'now=', Math.floor(Date.now() / 1000));
  });
}
