//! T2 — 用户价值域(KEY 9 + NSUB 2 + WAL 7 + USG 8 + CAT 7)。
//! FERRUM_V1:计划/订阅/额度窗域物理退役 —— 原 PLAN-01..08 改判为 NSUB(零订阅
//! 直调:钱包足额是唯一前置,空钱包 = 402 insufficient_balance)。
import { ok, eq, approx, status, code, sleep } from '../lib/util.mjs';

export const meta = { id: 'T2', title: '用户价值域' };

export async function run(ctx) {
  const { http, seed: S, t } = ctx;
  const admin = (m, p2, o = {}) => http.req(null, m, p2, { ...o, token: S.admin });
  const alice = (m, p2, o = {}) => http.req(null, m, p2, { ...o, token: S.alice.token });
  const base = S.settingsBaseline;
  const withSettings = async (patch, fn) => {
    await admin('PATCH', '/api/v1/admin/settings', { json: patch });
    try { await fn(); } finally {
      const restore = {};
      for (const k of Object.keys(patch)) restore[k] = base[k] ?? '';
      await admin('PATCH', '/api/v1/admin/settings', { json: restore });
    }
  };
  const chat = async (token, model, extra = {}) => http.req(null, 'POST', '/v1/chat/completions', {
    token, json: { model, messages: [{ role: 'user', content: 'hi' }], ...extra },
  });
  const waitLogs = async (token, minRows, timeout = 15000) => {
    const dl = Date.now() + timeout;
    while (Date.now() < dl) {
      const r = await http.req(null, 'GET', `/api/v1/usage/logs?page_size=100`, { token });
      if ((r.json?.total ?? 0) >= minRows) return r.json;
      await sleep(400);
    }
    throw new Error(`logs not settled (want ${minRows})`);
  };
  const waitRow = async (token, model, timeout = 15000) => {
    const dl = Date.now() + timeout;
    while (Date.now() < dl) {
      const r = await http.req(null, 'GET', `/api/v1/usage/logs?page_size=100`, { token });
      const hit = (r.json?.data ?? []).find((d) => d.virtual_model_name === model);
      if (hit) return hit;
      await sleep(400);
    }
    throw new Error(`row for ${model} not settled`);
  };
  // ---------- 密钥 ----------
  await t.case('KEY-01', '创建:明文一次性返回', async () => {
    const r = await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'k01' } });
    status(r, 201);
    // V52 创建响应 = 嵌套快照 `{key:{…,key:明文}}`(rust/interface/api/src/api/keys.rs:132-148)
    ok(/^sk-[A-Za-z0-9_-]{43}$/.test(r.json.key.key), `key shape: ${r.json.key.key?.slice(0, 12)}`);
  });

  await t.case('KEY-02', 'name 1/64/65 边界', async () => {
    ok((await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'x' } })).status === 201, 'len1 ok');
    ok((await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'y'.repeat(64) } })).status === 201, 'len64 ok');
    const r = await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'z'.repeat(65) } });
    status(r, 400);
  });

  await t.case('KEY-03', '列表:零明文 + suffix + limit/used', async () => {
    const r = await http.req(null, 'GET', '/api/v1/keys', { token: S.bob.token });
    status(r, 200);
    const list = r.json.keys ?? [];
    ok(list.length >= 1, 'keys listed');
    const body = JSON.stringify(r.json);
    ok(!/sk-[A-Za-z0-9_-]{40,}/.test(body), '零明文');
    ok(r.json.limit === 10 && r.json.used === list.length, `limit/used ${r.json.limit}/${r.json.used}`);
    ok(list[0].key_suffix && list[0].key_prefix, 'prefix/suffix present');
  });

  await t.case('KEY-04', '本人 reveal 明文一致', async () => {
    const kc = await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'kr' } });
    const id = kc.json.key.id;
    const r = await http.req(null, 'GET', `/api/v1/keys/${id}/reveal`, { token: S.bob.token });
    status(r, 200);
    eq(r.json.key, kc.json.key.key, 'reveal == created');
  });

  await t.case('KEY-05', '他人/不存在 reveal 同 404 防枚举', async () => {
    const kc = await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'kx' } });
    let r = await http.req(null, 'GET', `/api/v1/keys/${kc.json.key.id}/reveal`, { token: S.alice.token });
    status(r, 404, 'other user');
    r = await http.req(null, 'GET', '/api/v1/keys/999999/reveal', { token: S.bob.token });
    status(r, 404, 'not found');
  });

  await t.case('KEY-06', '启停:停用后网关 401 api_key_disabled', async () => {
    const kc = await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'kd' } });
    const key = kc.json.key.key;
    const keyId = kc.json.key.id;
    ok((await chat(key, 'vm-chat')).status === 200, 'works before');
    await http.req(null, 'PATCH', `/api/v1/keys/${keyId}`, { token: S.bob.token, json: { is_active: false } });
    const r = await chat(key, 'vm-chat');
    status(r, 401); code(r, 'api_key_disabled');
    await http.req(null, 'PATCH', `/api/v1/keys/${keyId}`, { token: S.bob.token, json: { is_active: true } });
    ok((await chat(key, 'vm-chat')).status === 200, 're-enabled');
  });

  await t.case('KEY-07', '删除:硬删 + 归因 SET NULL(行保留)', async () => {
    // 独立用户隔离断言面(该用户仅此一条经 key 的调用行)
    const cr = await admin('POST', '/api/v1/admin/users', { json: { username: 'kdel01', password: 'User#12345', email: 'kdel01@example.com' } });
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'kdel01', password: 'User#12345' } });
    const tok = lg.json.access_token;
    // FERRUM_V1:零订阅直调;调用资格只看钱包余额(管理员注资即取得)
    status(await admin('POST', `/api/v1/admin/users/${cr.json.user.id}/wallet/adjust`, { json: { amount: 5, memo: 'kdel01' } }), 200, 'kdel01 fund');
    const kc = await http.req(null, 'POST', '/api/v1/keys', { token: tok, json: { name: 'kdel' } });
    const key = kc.json.key.key;
    const keyId = kc.json.key.id;
    ok((await chat(key, S.vmFree.name)).status === 200, 'call once (via key)');
    await waitLogs(tok, 1);
    const before = await http.req(null, 'GET', '/api/v1/usage/logs?page_size=1', { token: tok });
    ok(before.json.data[0].api_key_id === keyId, `归因在(api_key_id=${before.json.data[0].api_key_id})`);
    const del = await http.req(null, 'DELETE', `/api/v1/keys/${keyId}`, { token: tok });
    status(del, 200);
    ok((await chat(key, S.vmFree.name)).status === 401, 'deleted key rejected');
    const after = await http.req(null, 'GET', '/api/v1/usage/logs?page_size=1', { token: tok });
    eq(after.json.data[0].id, before.json.data[0].id, '行保留(同 id)');
    eq(after.json.data[0].api_key_id, null, '归因置空');
  });

  await t.case('KEY-08', '上限 10 + 并发创建 12', async () => {
    const r = await admin('GET', '/api/v1/admin/settings');
    const before = (r.json.settings ?? r.json).max_api_keys_per_user;
    await admin('PATCH', '/api/v1/admin/settings', { json: { max_api_keys_per_user: 10 } });
    const who = await admin('POST', '/api/v1/admin/users', { json: { username: 'kuser1', password: 'User#12345', email: 'kuser1@example.com' } });
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'kuser1', password: 'User#12345' } });
    const tok = lg.json.access_token;
    const res = await Promise.all(Array.from({ length: 12 }, (_, i) =>
      http.req(null, 'POST', '/api/v1/keys', { token: tok, json: { name: 'c' + i } })));
    const okN = res.filter((x) => x.status === 201).length;
    const over = res.filter((x) => x.status === 409);
    eq(okN, 10, `DID-V-004 修复后并发恰好 10 成功(got ${okN})`);
    eq(over.length, 2, '2×409');
    const cnt = await http.req(null, 'GET', '/api/v1/keys', { token: tok });
    eq(cnt.json.used, 10, 'used 精确');
    await admin('PATCH', '/api/v1/admin/settings', { json: { max_api_keys_per_user: before ?? 10 } });
  });

  await t.case('KEY-09', 'api_key_prefix 影响新钥、不影响存量', async () => {
    const old = await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'pre-old' } });
    await admin('PATCH', '/api/v1/admin/settings', { json: { api_key_prefix: 'tk' } });
    const nw = await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'pre-new' } });
    ok(nw.json.key.key.startsWith('tk-'), `new prefix: ${nw.json.key.key.slice(0, 6)}`);
    ok(old.json.key.key.startsWith('sk-'), '存量不变');
    await admin('PATCH', '/api/v1/admin/settings', { json: { api_key_prefix: base.api_key_prefix } });
  });

  // ---------- 零订阅直调(FERRUM_V1:计划域退役后的唯一准入语义) ----------
  await t.case('NSUB-01', '零订阅 + 空钱包 → 402 insufficient_balance(钱包是唯一前置)', async () => {
    const who = await admin('POST', '/api/v1/admin/users', { json: { username: 'nsub01', password: 'User#12345', email: 'nsub01@example.com' } });
    status(who, 201, `create nsub01: ${who.text?.slice(0, 120)}`);
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'nsub01', password: 'User#12345' } });
    status(lg, 200, 'login');
    const r = await http.req(null, 'POST', '/v1/chat/completions', {
      token: lg.json.access_token,
      json: { model: 'vm-chat', messages: [{ role: 'user', content: 'hi' }] },
    });
    status(r, 402, `零钱包: ${r.text?.slice(0, 160)}`);
    code(r, 'insufficient_balance');
  });

  await t.case('NSUB-02', '管理员注资 → 直调 200(零订阅,无授权舞步)', async () => {
    const who = await admin('POST', '/api/v1/admin/users', { json: { username: 'nsub02', password: 'User#12345', email: 'nsub02@example.com' } });
    status(who, 201, `create nsub02: ${who.text?.slice(0, 120)}`);
    const uid = who.json.user.id;
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'nsub02', password: 'User#12345' } });
    status(lg, 200, 'login');
    const bal0 = (await http.req(null, 'GET', '/api/v1/wallet', { token: lg.json.access_token })).json.balance;
    status(await admin('POST', `/api/v1/admin/users/${uid}/wallet/adjust`, { json: { amount: 5, memo: 'nsub' } }), 200, 'fund');
    const r = await http.req(null, 'POST', '/v1/chat/completions', {
      token: lg.json.access_token,
      json: { model: 'vm-chat', messages: [{ role: 'user', content: 'hi' }] },
    });
    status(r, 200, `注资后直调: ${r.text?.slice(0, 160)}`);
    // 结算走异步 outbox(结构上秒级最终一致)⇒ 轮询到扣费可见,避免读快于 worker。
    let bal1 = bal0 + 5;
    const deadline = Date.now() + 5_000;
    while (Date.now() < deadline) {
      bal1 = (await http.req(null, 'GET', '/api/v1/wallet', { token: lg.json.access_token })).json.balance;
      if (bal1 < bal0 + 5) break;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    ok(bal1 < bal0 + 5, `调用已扣费(${bal0} → ${bal1})`);
    const me = await http.req(null, 'GET', '/api/v1/auth/me', { token: lg.json.access_token });
    eq(me.json.subscription ?? null, null, '零订阅(域已退役,me 无 subscription)');
  });

  // ---------- 钱包 ----------
  await t.case('WAL-01', '余额 USD 十进制', async () => {
    const r = await alice('GET', '/api/v1/wallet');
    status(r, 200);
    ok(typeof r.json.balance === 'number', `balance ${r.json.balance}`);
  });

  await t.case('WAL-02', '流水分页 clamp + 带符号', async () => {
    const r = await alice('GET', '/api/v1/wallet/transactions?page=0&page_size=999');
    status(r, 200);
    ok(Array.isArray(r.json.transactions ?? r.json.data), 'rows');
    const rows = r.json.transactions ?? r.json.data;
    ok(rows.every((x) => typeof x.amount === 'number'), 'numeric amount');
  });

  await t.case('WAL-03', '兑换正例:流水 + 余额精确', async () => {
    const bal0 = (await alice('GET', '/api/v1/wallet')).json.balance;
    const codeStr = S.redeemCodes[0];
    const r = await alice('POST', '/api/v1/rewards/codes/redeem', { json: { code: codeStr } });
    status(r, 200, `redeem: ${r.text?.slice(0, 120)}`);
    const bal1 = (await alice('GET', '/api/v1/wallet')).json.balance;
    approx(bal1, bal0 + 10, 1e-6, 'balance +10');
  });

  await t.case('WAL-04', '已核销/停用码 → 409', async () => {
    let r = await alice('POST', '/api/v1/rewards/codes/redeem', { json: { code: S.redeemCodes[0] } });
    status(r, 409); code(r, 'reward_already_claimed');
    r = await alice('POST', '/api/v1/rewards/codes/redeem', { json: { code: S.redeemCodes[1] } });
    ok([200, 409].includes(r.status), 'second fresh code redeem or state');
  });

  await t.case('WAL-05', '非法形态/不存在 同 404 redeem_invalid', async () => {
    let r = await alice('POST', '/api/v1/rewards/codes/redeem', { json: { code: 'short' } });
    status(r, 404); code(r, 'redeem_invalid');
    r = await alice('POST', '/api/v1/rewards/codes/redeem', { json: { code: 'AAAAA-AAAAA-AAAAA-AAAAA' } });
    status(r, 404); code(r, 'redeem_invalid');
  });

  await t.case('WAL-06', '兑换按分钟限流退役:入参零效果', async () => {
    // BERKELIUM_V1 D5:redeem_rate_limit_per_min 退役(未知码恒 404 redeem_invalid)。
    await withSettings({ redeem_rate_limit_per_min: 2 }, async () => {
      for (let i = 0; i < 3; i++) {
        const r = await alice('POST', '/api/v1/rewards/codes/redeem', { json: { code: 'ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ' } });
        status(r, 404); code(r, 'redeem_invalid');
      }
      const g = await admin('GET', '/api/v1/admin/settings');
      ok(g.json.settings.redeem_rate_limit_per_min === undefined, 'GET 回读零退役键');
    });
  });

  await t.case('WAL-07', '同码并发兑 ×8:恰一成功', async () => {
    const codeStr = S.redeemCodes[2];
    const res = await Promise.all(Array.from({ length: 8 }, () =>
      alice('POST', '/api/v1/rewards/codes/redeem', { json: { code: codeStr } })));
    eq(res.filter((x) => x.status === 200).length, 1, 'exactly one success');
    ok(res.filter((x) => x.status === 409).every((x) => x.json.error.code === 'reward_already_claimed'), 'others reward_already_claimed');
  });

  // ---------- 用量 ----------
  await t.case('USG-00', '生成确定性用量(3 次 vm-chat)', async () => {
    for (let i = 0; i < 3; i++) {
      const r = await chat(S.alice.token, 'vm-chat');
      status(r, 200, `chat #${i}: ${r.text?.slice(0, 120)}`);
    }
    await waitLogs(S.alice.token, 3);
  });

  await t.case('USG-01', '本人隔离(alice/bob 互不可见)', async () => {
    const r = await chat(S.bob.token, S.vmFree.name);
    status(r, 200, `bob vm-free call: ${r.text?.slice(0, 120)}`);
    await waitRow(S.bob.token, S.vmFree.name);
    const la = await alice('GET', '/api/v1/usage/logs?page_size=100');
    const lb = await http.req(null, 'GET', '/api/v1/usage/logs?page_size=100', { token: S.bob.token });
    ok((la.json.data ?? []).every((d) => d.virtual_model_name !== S.vmFree.name), 'alice 看不到 bob 的 vm-free 行');
    ok((lb.json.data ?? []).some((d) => d.virtual_model_name === S.vmFree.name), 'bob 有 vm-free 行');
  });

  await t.case('USG-02', 'summary/daily/timeseries 与 logs 对账', async () => {
    const sum = await alice('GET', '/api/v1/usage/summary');
    status(sum, 200);
    // FERRUM_V1 D8:方向维出参 `{direction, consumed:{…}, produced:{…}}`。
    const s = sum.json.consumed;
    console.log('[USG-02 summary]', JSON.stringify(s).slice(0, 400));
    const calls = s.calls;
    const cost = s.cost;
    ok(typeof calls === 'number' && calls >= 3, `calls ${calls}`);
    // 对账 = summary 与本人 logs 同数据集恒等(绝对金额假设 `3×单价` 在单轮
    // 共享库下失效:前序任务已给 alice 累积账单;改为按实际日志回算 = 用例本意)。
    let logsCost = 0; let logsCount = 0; let page = 1;
    for (;;) {
      const lr = await alice('GET', `/api/v1/usage/logs?page=${page}&page_size=100`);
      status(lr, 200);
      const rows = lr.json.data ?? [];
      // 用户行白名单无 cost 键(资金在钱包域);折后应结额 = quote。
      for (const d of rows) { logsCost += d.quote ?? 0; logsCount += 1; }
      const total = lr.json.total ?? logsCount;
      if (logsCount >= total || rows.length === 0) break;
      page += 1;
    }
    ok(logsCount >= 3, `logs rows ${logsCount}`);
    approx(cost, logsCost, 1e-4, `summary cost ${cost} vs logs sum ${logsCost}`);
    eq(calls, logsCount, 'summary.calls == 明细行数(同数据集恒等)');
    const daily = await alice('GET', '/api/v1/usage/daily');
    status(daily, 200);
    const points = daily.json.points ?? [];
    const dcalls = points.reduce((a, b) => a + (b.calls ?? 0), 0);
    ok(dcalls >= 3, `daily calls ${dcalls}`);
    const ts = await alice('GET', '/api/v1/usage/timeseries?granularity=hour');
    status(ts, 200);
    const hp = ts.json.points ?? [];
    const hcalls = hp.reduce((a, b) => a + (b.calls ?? 0), 0);
    ok(hcalls >= 3, `hour sum ${hcalls}`);
  });

  await t.case('USG-03', '日志行形态:计费/归因展示口径', async () => {
    const r = await alice('GET', '/api/v1/usage/logs?page_size=10');
    const row = (r.json.data ?? [])[0];
    ok(row, 'row exists');
    ok(typeof row.prompt_tokens === 'number' && typeof row.completion_tokens === 'number', 'token fields');
    ok(typeof row.list === 'number' && typeof row.quote === 'number' && typeof row.virtual_model_name === 'string', '原价/折后额/模型名');
    // STRATUM_V1 D3(用户域用量行白名单投影,gateway.rs::user_usage_rows):
    // 行键集 ≡ 允许清单,上游归因位(channel_id/credential_id/channel_slug/
    // credential_label/user_id)一律不外泄 —— 旧「归因字段在」是收口前基线。
    // FLEROVIUM D4/D5(令④⑤⑥):两型 record_type + 原价/倍率/应结额 + 钱包
    // 实付/实收/欠额投影(资金不在调用行)。
    const allowed = [
      'api_key_id', 'api_key_name', 'attempt_no', 'billing_mode', 'cached_tokens',
      'client_ip', 'completion_tokens', 'counterparty', 'created_at', 'direction',
      'duration_ms', 'error_message', 'finished_at', 'http_status', 'id', 'latency_ms',
      'list', 'multiplier', 'paid', 'payee_kind', 'payer_kind', 'phase', 'prompt_tokens',
      'quote', 'reasoning_effort', 'received', 'record_type', 'request_id',
      'request_path', 'settlement_status', 'started_at', 'started_at_source', 'status',
      'stream', 'total_tokens', 'ttft_ms', 'unbilled', 'upstream_endpoint',
      'usage_estimated', 'user_agent', 'username', 'virtual_model_name',
    ].sort().join(',');
    eq(Object.keys(row).sort().join(','), allowed, `行键集 = 白名单投影: ${JSON.stringify(Object.keys(row))}`);
    ok(row.channel_id === undefined && row.credential_id === undefined && row.channel_slug === undefined,
      '归因位零外泄(反向锚)');
  });

  await t.case('USG-04', 'summary 负例:倒序/超长区间/坏日期', async () => {
    // 区间入参 = `from`/`to`(UTC epoch 整数秒;reports.rs::RangeQuery —— YMD 串退役)
    const now = Math.floor(Date.now() / 1000);
    let r = await alice('GET', `/api/v1/usage/summary?from=${now}&to=${now - 86_400}`);
    status(r, 400, 'reversed');
    r = await alice('GET', `/api/v1/usage/summary?from=946_684_800&to=${now}`.replace(/_/g, ''));
    status(r, 400, `too long: got ${r.status}`);
    r = await alice('GET', '/api/v1/usage/summary?from=bad-date');
    status(r, 400);
  });

  await t.case('USG-05', 'hour 桶带 ±HH:MM 后缀(tz=480)', async () => {
    const r = await alice('GET', '/api/v1/usage/timeseries?granularity=hour&tz_offset_minutes=480');
    status(r, 200);
    const hp = r.json.points ?? [];
    ok(hp.length > 0, 'points');
    const withOffset = hp.filter((p) => /[+-]\d{2}:\d{2}$/.test(p.datetime ?? p.bucket ?? ''));
    ok(withOffset.length === hp.length, 'hour 桶键全部带偏移后缀');
  });

  await t.case('USG-06', 'API key 访问 usage 面(GatewayAuth)', async () => {
    const kc = await alice('POST', '/api/v1/keys', { json: { name: 'usg' } });
    const key = kc.json.key.key;
    for (const p of ['/api/v1/usage/logs', '/api/v1/usage/summary', '/api/v1/usage/daily', '/api/v1/usage/timeseries?granularity=day']) {
      const r = await http.req(null, 'GET', p, { token: key });
      status(r, 200, p);
    }
  });

  await t.case('USG-07', 'logs 分页 clamp', async () => {
    let r = await alice('GET', '/api/v1/usage/logs?page=0&page_size=999');
    status(r, 200);
    ok(r.json.page === 1 && r.json.page_size <= 100, 'clamp ok');
  });

  await t.case('USG-08', 'status 闭集校验', async () => {
    const r = await alice('GET', '/api/v1/usage/logs?status=bogus');
    status(r, 400); code(r, 'invalid_usage_status');
  });

  // FERRUM_V1:`/api/v1/usage/quota` 随计划/额度域物理退役(USG-09 原用例删除;
  // 物理拆除负控统一收口在 plutonium_pressure.mjs P9)。

  // ---------- 目录(VANTAGE_V1 D10:订阅即目录 V16,零目录访问配置位)----------
  await t.case('CAT-01', '匿名可读目录(models_public 出厂 true)/ 带凭证 200', async () => {
    ok(base.catalog_open === undefined, 'catalog_open 键应已从 settings 出参退役');
    ok(base.models_anon_rate_limit_rpm === undefined, '匿名节流键应已退役');
    // STRONTIUM_V1 D6(127):models_public 出厂 true = 目录免鉴权与门户同地位。
    let r = await http.req(null, 'GET', '/v1/models');
    status(r, 200); eq(r.json.object, 'list', '匿名目录信封');
    r = await http.req(null, 'GET', '/v1/models', { token: S.alice.token });
    status(r, 200);
  });

  await t.case('CAT-02', '退役入参零效果:PUT catalog_open 不改目录语义', async () => {
    await withSettings({ catalog_open: true }, async () => {
      status(await http.req(null, 'GET', '/v1/models'), 200, '退役开关写入后目录语义不变');
      const g = await admin('GET', '/api/v1/admin/settings');
      ok(g.json.settings.catalog_open === undefined, 'GET 回读零 catalog_open 键');
    });
  });

  await t.case('CAT-03', '目录可见集 == 调用可服务集(零订阅门槛)', async () => {
    // 建一个「有路由」的活跃平台模型:目录与调用同吃「is_active ∧ 活跃腿」谓词。
    // 上游模型取种子夹具(台账自持事实源;零「先列表再取首行」的隐式顺序依赖)。
    ok(S.pmChat && S.pmChat.id, `种子物理模型缺失: ${JSON.stringify(S.pmChat)}`);
    const mk = await admin('POST', '/api/v1/admin/virtual-models', {
      json: { name: 'vm-unplanned-t2', input_price: 10, output_price: 30, cache_price: 0 },
    });
    status(mk, 201, `建未挂列模型: ${mk.text?.slice(0, 160)}`);
    // 契约:创建 = 扁平实体快照,更新 = `{ virtual_model }`(AGENTS「创建除外」)
    const vmId = mk.json.id ?? mk.json.virtual_model?.id;
    ok(vmId, `创建响应缺 id: ${mk.text?.slice(0, 200)}`);
    const rt = await admin('POST', `/api/v1/admin/virtual-models/${vmId}/routes`, {
      json: { physical_model_uid: S.pmChat.id },
    });
    status(rt, 201, `挂路由(排除「无路由 503」干扰因): ${rt.text?.slice(0, 160)}`);
    try {
      const r = await http.req(null, 'GET', '/v1/models', { token: S.alice.token });
      status(r, 200);
      const ids = (r.json.data ?? []).map((m) => m.id);
      ok(ids.includes('vm-unplanned-t2'), `可服务集含新模型: ${JSON.stringify(ids.slice(0, 8))}`);
      // 目录同一集合 ⇒ 可服务即可调用(FERRUM_V1:零订阅/零限额前置,钱包足额即行)。
      const call = await http.req(null, 'POST', '/v1/chat/completions', {
        token: S.alice.token,
        json: { model: 'vm-unplanned-t2', messages: [{ role: 'user', content: 'hi' }] },
      });
      status(call, 200, `目录内模型可调用: ${call.text?.slice(0, 160)}`);
    } finally {
      await admin('DELETE', `/api/v1/admin/virtual-models/${vmId}`);
    }
  });

  await t.case('CAT-04', '集合 = 全部可服务模型;新用户同集(零订阅门槛,管理员不豁免)', async () => {
    const authed = await http.req(null, 'GET', '/v1/models', { token: S.alice.token });
    status(authed, 200);
    const ids = (authed.json.data ?? []).map((m) => m.id);
    ok(ids.includes('vm-chat'), `可服务集含 vm-chat: ${JSON.stringify(ids.slice(0, 8))}`);
    // 新注用户(零订阅、零流水)→ 同一可服务集(FERRUM_V1:订阅网关物理退役)。
    // 注册响应 = 用户快照(零令牌),故须显式登录取 access。
    const reg = await http.req(null, 'POST', '/api/v1/auth/register', {
      json: { username: 't2nosub', password: 'Passw0rd8', email: 't2nosub@example.com' },
    });
    status(reg, 201, `register: ${reg.text?.slice(0, 160)}`);
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', {
      json: { username: 't2nosub', password: 'Passw0rd8' },
    });
    status(lg, 200, `login: ${lg.text?.slice(0, 160)}`);
    const none = await http.req(null, 'GET', '/v1/models', { token: lg.json.access_token });
    status(none, 200);
    // 零订阅门槛退役(TOPAZ D2/V140):无订阅用户可见**全部可服务模型**,
    // 目录集只由「is_active ∧ 活跃腿」决定,与订阅解耦(管理员亦无特权臂)。
    const noneIds = (none.json.data ?? []).map((m) => m.id);
    ok(noneIds.length > 0, '无订阅用户仍见可服务集(零订阅门槛退役)');
    eq(noneIds.sort().join(','), [...ids].sort().join(','), '目录集与订阅解耦(同可服务集)');
  });

  await t.case('CAT-05', '出参 = 官方 Model 四字段(零协议/模态元数据,V9)', async () => {
    const r = await http.req(null, 'GET', '/v1/models', { token: S.alice.token });
    status(r, 200);
    const m = (r.json.data ?? []).find((x) => x.id === 'vm-chat');
    ok(m, 'vm-chat listed');
    eq(Object.keys(m).sort().join(','), 'created,id,object,owned_by', `官方四字段: ${JSON.stringify(Object.keys(m))}`);
    eq(m.object, 'model', 'object 键');
    ok(Number.isInteger(m.created) && m.created > 0, `created 为正整数 epoch: ${m.created}`);
  });

  await t.case('CAT-06', 'owned_by 随 brand_name(FIND-02:禁硬编码技术标识)', async () => {
    await withSettings({ brand_name: 'T2 Acme-GW' }, async () => {
      const r = await http.req(null, 'GET', '/v1/models', { token: S.alice.token });
      const m = (r.json.data ?? []).find((x) => x.id === 'vm-chat');
      ok(m, 'vm-chat listed');
      eq(m.owned_by, 't2acme-gw', `owned_by = 品牌 slug: ${m.owned_by}`);
    });
    const back = await http.req(null, 'GET', '/v1/models', { token: S.alice.token });
    const m2 = (back.json.data ?? []).find((x) => x.id === 'vm-chat');
    ok(m2.owned_by !== 't2acme-gw', '品牌复原后 owned_by 随之复原');
  });

  await t.case('CAT-07', '目录匿名面零敏感数据', async () => {
    const r = await http.req(null, 'GET', '/v1/models');
    status(r, 200);
    const body = JSON.stringify(r.json);
    ok(!/user_id|subscription|wallet|balance|virtual_model_id/i.test(body), '无用户敏感面');
  });
}
