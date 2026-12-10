//! PROBE2 — T2 缺陷取证:密钥上限/目录可见性/日志字段形态(FERRUM_V1:零订阅门槛)。
import { ok, status, sleep } from '../lib/util.mjs';

export const meta = { id: 'PROBE2', title: 'T2 取证' };
export async function run(ctx) {
  const { http, seed: S, t } = ctx;
  const admin = (m, p2, o = {}) => http.req(null, m, p2, { ...o, token: S.admin });
  const alice = (m, p2, o = {}) => http.req(null, m, p2, { ...o, token: S.alice.token });

  await t.case('P1', 'alice 目录与钱包(零订阅域)', async () => {
    const cat = await alice('GET', '/v1/models');
    console.log('[alice catalog]', JSON.stringify(cat.json).slice(0, 500));
    const w = await alice('GET', '/api/v1/wallet');
    console.log('[alice wallet]', JSON.stringify(w.json).slice(0, 300));
    const me = await admin('GET', `/api/v1/admin/users/${S.alice.id}`);
    console.log('[alice subscription]', JSON.stringify(me.json.subscription ?? null));
  });

  await t.case('P2', 'kuser1 顺序第 13 把钥匙', async () => {
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'kuser1', password: 'User#12345' } });
    const tok = lg.json.access_token;
    const cnt = await http.req(null, 'GET', '/api/v1/keys', { token: tok });
    console.log('[kuser1 used]', JSON.stringify(cnt.json).slice(0, 120));
    const r = await http.req(null, 'POST', '/api/v1/keys', { token: tok, json: { name: 'seq13' } });
    console.log('[seq13 status]', r.status, r.text?.slice(0, 150));
  });

  await t.case('P3', 'bob 日志行字段形态', async () => {
    await http.req(null, 'POST', '/v1/chat/completions', { token: S.bob.token, json: { model: 'vm-chat', messages: [{ role: 'user', content: 'hi' }] } });
    await sleep(3000);
    const r = await http.req(null, 'GET', '/api/v1/usage/logs?page_size=1', { token: S.bob.token });
    console.log('[bob log row]', JSON.stringify((r.json.data ?? [])[0] ?? r.json).slice(0, 500));
  });
}
