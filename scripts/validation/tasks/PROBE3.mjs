//! PROBE3 — 钱包/顺序密钥上限/目录复测(FERRUM_V1:计划窗口域物理退役)。
import { ok, eq, status, sleep } from '../lib/util.mjs';

export const meta = { id: 'PROBE3', title: '钱包与密钥上限取证' };
export async function run(ctx) {
  const { http, seed: S, t } = ctx;
  const admin = (m, p2, o = {}) => http.req(null, m, p2, { ...o, token: S.admin });
  const alice = (m, p2, o = {}) => http.req(null, m, p2, { ...o, token: S.alice.token });

  await t.case('P1', '钱包余额与目录(零订阅前置)', async () => {
    const w = await alice('GET', '/api/v1/wallet');
    console.log('[alice wallet]', JSON.stringify(w.json).slice(0, 300));
    const cat = await alice('GET', '/v1/models');
    console.log('[alice catalog]', JSON.stringify(cat.json).slice(0, 300));
    const r = await http.req(null, 'POST', '/v1/chat/completions', { token: S.alice.token, json: { model: 'vm-chat', messages: [{ role: 'user', content: 'hi' }] } });
    console.log('[alice chat]', r.status, r.text?.slice(0, 120));
  });

  await t.case('P2', '顺序密钥上限(10 上限)', async () => {
    const cr = await admin('POST', '/api/v1/admin/users', { json: { username: 'klim01', password: 'User#12345', email: 'klim01@example.com' } });
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'klim01', password: 'User#12345' } });
    const tok = lg.json.access_token;
    const statuses = [];
    for (let i = 0; i < 12; i++) {
      const r = await http.req(null, 'POST', '/api/v1/keys', { token: tok, json: { name: 's' + i } });
      statuses.push(r.status);
      if (r.status !== 201) console.log(`[key #${i + 1}]`, r.status, r.text?.slice(0, 150));
    }
    console.log('[sequential key statuses]', statuses.join(','));
  });

  // FERRUM_V1:原 P3「并发订阅 500 复现」随订阅域物理退役删除。
}
