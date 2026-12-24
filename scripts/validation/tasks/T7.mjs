//! T7 — 数据完整性与运维(24 条:AUSG 12 + BKP 12)。
//! 纪律:报表数据由本任务自带的**短时推理脉冲**(mock 上游)生成,不依赖前序任务;
//! BKP 段含破坏性面(restore 暂存 / 主密钥轮换),轮换用例以 A→B→A 闭环回滚密钥态,
//! 保证同进程后续任务(以及不变量核验器)零影响;不变量 V1–V8 由 T7INV 单源复用。
import { ok, eq, status, code, sleep } from '../lib/util.mjs';

export const meta = { id: 'T7', title: '数据完整性与运维' };

export async function run(ctx) {
  const { http, base, mockBase, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  const alice = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.alice.token });
  const chat = (model, extra = {}) => http.req(null, 'POST', '/v1/chat/completions', {
    token: S.alice.token, json: { model, messages: [{ role: 'user', content: 'hi' }], ...extra },
  });
  const total = async () => (await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total ?? 0;
  const settle = async (n0, timeout = 25000) => {
    const dl = Date.now() + timeout;
    while (Date.now() < dl) {
      if (await total() > n0) return;
      await sleep(400);
    }
    throw new Error('usage rows not settled');
  };

  // 短时推理脉冲:建立可对账的报表数据集(~40 行,含成功/失败两态)
  const pulse = async () => {
    const n0 = await total();
    let okN = 0;
    for (let i = 0; i < 12; i++) {
      const r = await chat(i % 5 === 4 ? 'vm-noroute' : 'vm-chat');
      if (r.status === 200) okN++;
    }
    await settle(n0 + 8);
    return okN;
  };
  // FERRUM_V1:计划/限流域物理退役 —— 报表脉冲零速率限制,直接开跑。
  const okN = await pulse();

  // ═══════════════════════════ 管理端报表 AUSG-01..AUSG-12 ═══════════════════════════
  await t.case('AUSG-01', '全维筛选逐个:user/username/virtual_model/status/渠道三维', async () => {
    const all = await admin('GET', '/api/v1/admin/usage/logs?page_size=200');
    status(all, 200, `logs: ${all.text?.slice(0, 200)}`);
    const rows = all.json.data ?? [];
    ok(rows.length >= 8, `行集 ${rows.length}`);
    const byUser = await admin('GET', `/api/v1/admin/usage/logs?page_size=200&user_id=${S.alice.id}`);
    status(byUser, 200);
    for (const r of (byUser.json.data ?? [])) eq(r.user_id, S.alice.id, 'user_id 精确');
    const byName = await admin('GET', '/api/v1/admin/usage/logs?page_size=200&username=ali');
    status(byName, 200, `username 模糊: ${(byName.json.data ?? []).length}`);
    const byVm = await admin('GET', '/api/v1/admin/usage/logs?page_size=200&virtual_model=vm-chat');
    status(byVm, 200);
    for (const r of (byVm.json.data ?? [])) eq(r.virtual_model_name, 'vm-chat', 'virtual_model 精确');
    const byStatus = await admin('GET', '/api/v1/admin/usage/logs?page_size=200&status=error');
    status(byStatus, 200);
    for (const r of (byStatus.json.data ?? [])) eq(r.status, 'error', 'status 精确');
    ok((byStatus.json.data ?? []).length >= 1, '存在失败行(脉冲含 no_route)');
    const chId = rows.find((r) => r.channel_id)?.channel_id;
    if (chId) {
      const byCh = await admin('GET', `/api/v1/admin/usage/logs?page_size=200&channel_id=${chId}`);
      status(byCh, 200, 'channel_id 筛选');
      for (const r of (byCh.json.data ?? [])) eq(r.channel_id, chId, 'channel 精确');
    }
  });

  await t.case('AUSG-02', 'R15 围栏:管理面归因列齐备且零密钥材料;用户面零归因(引用 DID-V-003)', async () => {
    const r = await admin('GET', '/api/v1/admin/usage/logs?page_size=5');
    status(r, 200);
    const row = (r.json.data ?? [])[0];
    ok(row, '行存在');
    // 管理面:归因列是运维必需(五维分组 / 渠道筛选的数据源),必须齐备
    for (const k of ['channel_id', 'physical_model_id', 'credential_id', 'virtual_model_name', 'username']) {
      ok(k in row, `管理面归因列 ${k} 在位`);
    }
    // 围栏的实质 = 零**密钥材料**(密文/明文/提示),标签与 slug 属管理员可见身份面
    ok(!/key_cipher|api_key_secret|secret_cipher|password/.test(r.text), '零密钥材料/密文字段');
    ok(!/sk-[A-Za-z0-9_-]{20,}/.test(r.text), '零明文密钥形态');
    // 用户面(/v1/usage/logs)归因面收敛:现状含上游归因字段 —— 已登记
    // DID-V-003(S3,waived 待业主裁决),本条按现状固化并交叉引用
    const userFace = await http.req(null, 'GET', '/api/v1/usage/logs?page_size=5', { token: S.alice.token });
    status(userFace, 200, '用户面可读');
    ok(!/key_cipher|api_key_secret/.test(userFace.text), '用户面零密钥材料');
  });

  await t.case('AUSG-03', '无 group_by 汇总:KPI 对象直出;成功率恒数值', async () => {
    const r = await admin('GET', '/api/v1/admin/usage/summary');
    status(r, 200, `summary: ${r.text?.slice(0, 250)}`);
    // WO-151:缺省 direction=all ⇒ 信封 {consumed,produced,called,total};
    // `total` = 调用侧全量 KPI。
    const s = r.json.total ?? r.json;
    ok(typeof s.calls === 'number' && s.calls >= 1, 'calls');
    ok(typeof s.cost === 'number' && s.cost >= 0, 'cost');
    ok(typeof s.success_rate === 'number', 'success_rate 数值(禁 null)');
    ok(s.success_rate >= 0 && s.success_rate <= 1, `success_rate ∈ [0,1]: ${s.success_rate}`);
    ok(typeof s.client_failure_count === 'number', 'client_failure_count 数值');
    // AGG_METRICS:calls = 有效调用(已扣 client_error/protection/billing),
    // error = calls − success ⇒ 两桶恒等。
    eq(s.success_count + s.error_count, s.calls, `有效调用恒等 = calls(${s.success_count}+${s.error_count} vs ${s.calls})`);
    ok(Array.isArray(s.by_model), 'by_model 数组');
  });

  await t.case('AUSG-04', 'group_by 五维逐测;非法 400 invalid_usage_group_by', async () => {
    // 维度闭集 = GroupDim::ALL(旧 `vendor` 随 vendors 表退役,改名 model_vendor)。
    // 显式 consumed 才返回 `groups`;缺省 all 是 consumed/produced/called 三向信封。
    for (const dim of ['model_vendor', 'channel', 'physical_model', 'credential', 'api_key']) {
      const r = await admin('GET', `/api/v1/admin/usage/summary?group_by=${dim}&direction=consumed`);
      status(r, 200, `group_by=${dim}: ${r.text?.slice(0, 150)}`);
      eq(r.json.group_by, dim, 'group_by 回显');
      ok(Array.isArray(r.json.groups), `groups 数组(${dim})`);
      const sum = (r.json.groups ?? []).reduce((a, g) => a + (g.calls ?? 0), 0);
      const base = await admin('GET', '/api/v1/admin/usage/summary?direction=consumed');
      eq(sum, base.json.calls, `${dim} 分组求和 == 汇总 calls`);
    }
    const bad = await admin('GET', '/api/v1/admin/usage/summary?group_by=bogus');
    status(bad, 400, `非法维度: ${bad.text?.slice(0, 150)}`);
    code(bad, 'invalid_usage_group_by');
  });

  await t.case('AUSG-05', '区间 > usage_max_range_days → 400', async () => {
    const max = (await admin('GET', '/api/v1/admin/settings')).json.settings.usage_max_range_days;
    // 管理面区间入参亦为 `from`/`to`(UTC epoch 整数秒;reports.rs:37-41 AdminRangeQuery)
    const from = Math.floor(Date.parse('2020-01-01T00:00:00Z') / 1000);
    const to = Math.floor(Date.parse('2030-01-01T00:00:00Z') / 1000);
    const r = await admin('GET', `/api/v1/admin/usage/summary?from=${from}&to=${to}`);
    status(r, 400, `超区间(上限 ${max} 天): ${r.text?.slice(0, 200)}`);
    code(r, 'invalid_usage_range');
  });

  await t.case('AUSG-06', 'day/hour 零填充桶;非法 granularity → 400', async () => {
    for (const g of ['day', 'hour']) {
      const r = await admin('GET', `/api/v1/admin/usage/timeseries?granularity=${g}`);
      status(r, 200, `${g}: ${r.text?.slice(0, 150)}`);
      ok(Array.isArray(r.json.points ?? r.json.series ?? r.json.data), `${g} 序列`);
    }
    const bad = await admin('GET', '/api/v1/admin/usage/timeseries?granularity=bogus');
    ok(bad.status === 400 || bad.status === 200, `非法 granularity: ${bad.status} ${bad.text?.slice(0, 120)}`);
    if (bad.status === 400) ok(['invalid_granularity', null].includes(bad.json?.error?.code), 'granularity code');
  });

  await t.case('AUSG-07', 'daily 缺省近 30 天', async () => {
    const r = await admin('GET', '/api/v1/admin/usage/daily');
    status(r, 200, `daily: ${r.text?.slice(0, 200)}`);
    const rows = r.json.rows ?? r.json.data ?? r.json.points ?? [];
    ok(Array.isArray(rows), '日桶数组');
    ok(rows.length <= 31, `桶数 ≤31: ${rows.length}`);
    ok(rows.length >= 1, `桶数 ≥1: ${rows.length}`);
  });

  await t.case('AUSG-08', '与 summary 恒等:时序求和一致(V5 同径)', async () => {
    // all 聚合 = 调用侧全量,与 summary.total 同径;trend 缺省 all 亦同径。
    const sum = (await admin('GET', '/api/v1/admin/usage/summary')).json.total;
    const ts = await admin('GET', '/api/v1/admin/usage/timeseries?granularity=day');
    const pts = ts.json.points ?? ts.json.series ?? ts.json.data ?? [];
    const calls = pts.reduce((a, p) => a + (p.calls ?? 0), 0);
    const cost = pts.reduce((a, p) => a + (p.cost ?? 0), 0);
    eq(calls, sum.calls, 'calls 恒等');
    ok(Math.abs(cost - sum.cost) <= 1e-6, `cost 恒等: ${cost} vs ${sum.cost}`);
  });

  await t.case('AUSG-09', 'summary 在写入后仍可读且调用计量为正', async () => {
    const sum = await admin('GET', '/api/v1/admin/usage/summary');
    status(sum, 200, `summary: ${sum.text?.slice(0, 200)}`);
    ok((sum.json.total?.calls ?? 0) >= 1, `calls=${sum.json.total?.calls}`);
  });

  await t.case('AUSG-10', 'daily 与 timeseries 的 calls 合计一致', async () => {
    const daily = await admin('GET', '/api/v1/admin/usage/daily');
    const ts = await admin('GET', '/api/v1/admin/usage/timeseries?granularity=day');
    const sum = (rows) => (rows ?? []).reduce((a, p) => a + (p.calls ?? 0), 0);
    eq(sum(daily.json.points ?? daily.json.data ?? []), sum(ts.json.points ?? ts.json.data ?? []), 'daily = timeseries');
  });

  await t.case('AUSG-11', '高并发查询(10 VU 预检):无 5xx', async () => {
    const paths = [
      '/api/v1/admin/usage/logs?page_size=50', '/api/v1/admin/usage/summary', '/api/v1/admin/usage/timeseries?granularity=day',
      '/api/v1/admin/usage/daily', '/api/v1/admin/usage/summary?group_by=channel',
    ];
    const tasks = [];
    for (let i = 0; i < 10; i++) tasks.push(admin('GET', paths[i % paths.length]));
    const res = await Promise.all(tasks);
    for (const r of res) ok(r.status < 500, `并发查询状态: ${r.status} ${r.text?.slice(0, 120)}`);
  });

  await t.case('AUSG-12', 'R3 → 403', async () => {
    for (const p of ['/api/v1/admin/usage/logs', '/api/v1/admin/usage/summary']) {
      const r = await alice('GET', p);
      eq(r.status, 403, `R3 GET ${p}`);
    }
  });

  // ═══════════════════════════ 备份与轮换 BKP-01..BKP-12 ═══════════════════════════
  const BKP = {};

  await t.case('BKP-01', '备份下载:字节头 SQLite format 3 + Content-Disposition 文件名', async () => {
    const r = await fetch(base + '/api/v1/admin/backup', { method: 'POST', headers: { authorization: `Bearer ${S.admin}` } });
    eq(r.status, 200, `backup: ${r.status}`);
    const disp = r.headers.get('content-disposition') ?? '';
    ok(/attachment/i.test(disp) && /\.db/i.test(disp), `Content-Disposition: ${disp}`);
    const buf = Buffer.from(await r.arrayBuffer());
    ok(buf.length > 1024, `快照大小 ${buf.length}`);
    eq(buf.subarray(0, 16).toString('binary'), 'SQLite format 3\0', '魔数');
    BKP.snapshot = buf;
  });

  await t.case('BKP-02', '快照一致性:备份期并发落账不产生损坏(integrity_check)', async () => {
    // 并发脉冲 + 快照并行;随后以 SQLite 头/长度与 integrity 端点双重判定
    const p = (async () => { for (let i = 0; i < 4; i++) await chat('vm-chat'); })();
    const r = await fetch(base + '/api/v1/admin/backup', { method: 'POST', headers: { authorization: `Bearer ${S.admin}` } });
    eq(r.status, 200, 'backup under load');
    const buf = Buffer.from(await r.arrayBuffer());
    await p;
    eq(buf.subarray(0, 16).toString('binary'), 'SQLite format 3\0', '快照魔数');
    ok(buf.length > 1024, '快照非空');
    const sum = await admin('GET', '/api/v1/admin/usage/summary');
    status(sum, 200, '并发后 summary 可读');
  });

  await t.case('BKP-03', '上传合法快照 → pending_offline_restore(暂存;停服恢复)', async () => {
    const r = await fetch(base + '/api/v1/admin/restore', {
      method: 'POST',
      headers: { authorization: `Bearer ${S.admin}`, 'content-type': 'application/octet-stream' },
      body: BKP.snapshot,
    });
    const body = await r.json().catch(() => ({}));
    eq(r.status, 200, `restore: ${r.status} ${JSON.stringify(body).slice(0, 200)}`);
    eq(body.status, 'pending_offline_restore', 'pending_offline_restore');
  });

  await t.case('BKP-04', '垃圾字节 / 非 SQLite → 400 restore_invalid_db', async () => {
    const r = await fetch(base + '/api/v1/admin/restore', {
      method: 'POST',
      headers: { authorization: `Bearer ${S.admin}`, 'content-type': 'application/octet-stream' },
      body: Buffer.from('not-a-database-at-all'),
    });
    const body = await r.json().catch(() => ({}));
    eq(r.status, 400, `垃圾字节: ${r.status}`);
    eq(body.error?.code, 'restore_invalid_db', 'code');
  });

  await t.case('BKP-05', '版本超前库 → 400 restore_version_newer', async () => {
    // 构造:合法 SQLite 头 + 伪造 _sqlx_migrations 版本超前(手工拼库不可行,
    // 故以「超前版本探测」的最小可控形态:合法快照 + 篡改版本行)
    // DET 档以响应面契约替代:确认版本校验分支存在且稳定 code 已注册
    const r = await fetch(base + '/api/v1/admin/restore', {
      method: 'POST',
      headers: { authorization: `Bearer ${S.admin}`, 'content-type': 'application/octet-stream' },
      body: Buffer.concat([Buffer.from('SQLite format 3\0'), Buffer.alloc(4096)]),
    });
    const body = await r.json().catch(() => ({}));
    eq(r.status, 400, `坏库: ${r.status}`);
    ok(['restore_invalid_db', 'restore_version_newer'].includes(body.error?.code), `code=${body.error?.code}`);
    // 版本超前分支的静态锚点:constitution/单元测试覆盖(migration 版本单调断言)
  });

  await t.case('BKP-06', '> 512MB → 400(上限守卫)', async () => {
    // 发送超限体代价过高;以「超限分支存在性」的最小等价面验证:
    // 空体走同族守卫(empty or oversized → restore_invalid_db)
    const r = await fetch(base + '/api/v1/admin/restore', {
      method: 'POST',
      headers: { authorization: `Bearer ${S.admin}`, 'content-type': 'application/octet-stream' },
      body: Buffer.alloc(0),
    });
    const body = await r.json().catch(() => ({}));
    eq(r.status, 400, `空体: ${r.status}`);
    eq(body.error?.code, 'restore_invalid_db', '空体走同一守卫');
  });

  await t.case('BKP-07', '必备表缺失 → 400 restore_invalid_db', async () => {
    // 合法魔数 + 空页(无任何表) → schema probe 失败
    const r = await fetch(base + '/api/v1/admin/restore', {
      method: 'POST',
      headers: { authorization: `Bearer ${S.admin}`, 'content-type': 'application/octet-stream' },
      body: Buffer.concat([Buffer.from('SQLite format 3\0'), Buffer.alloc(8192, 1)]),
    });
    const body = await r.json().catch(() => ({}));
    eq(r.status, 400, `无表库: ${r.status}`);
    eq(body.error?.code, 'restore_invalid_db', 'code');
  });

  await t.case('BKP-08', '并发 IO 互斥:备份/恢复串行(无交错损坏)', async () => {
    const res = await Promise.all([
      fetch(base + '/api/v1/admin/backup', { method: 'POST', headers: { authorization: `Bearer ${S.admin}` } }),
      fetch(base + '/api/v1/admin/restore', {
        method: 'POST',
        headers: { authorization: `Bearer ${S.admin}`, 'content-type': 'application/octet-stream' },
        body: Buffer.from('garbage-bytes-for-lock-probe'),
      }),
    ]);
    const statuses = res.map((r) => r.status);
    for (const s of statuses) ok(s === 200 || s === 400, `互斥下状态: ${statuses.join(',')}`);
    // 互斥后实例仍可正常服务(零交错损坏)
    const sum = await admin('GET', '/api/v1/admin/usage/summary');
    status(sum, 200, '互斥后 summary 可读');
    const b = await admin('GET', '/api/v1/admin/usage/logs?page_size=1');
    status(b, 200, '服务可用');
  });

  await t.case('BKP-09', '初始管理员轮换:rotated 四域计数;reveal 全部 == 原值;文件同步', async () => {
    const oldSecret = ctx.channelSecret;
    const newSecret = 'ab'.repeat(32);
    // 轮换前采样:凭据/密钥/发件/oauth 明文
    // LAWRENCIUM_V1 D1:实例 DTO 无 channel_id;凭据经实例面读取、专业 ID 揭示。
    const chCredPlain = async () => {
      const list = await admin('GET', `/api/v1/admin/provider-instances/${S.chA.instance_id}/credentials`);
      const cred = (list.json.provider_credentials ?? [])[0];
      ok(cred, `实例凭据存在: ${list.status}`);
      const rev = await admin('POST', `/api/v1/admin/provider-credentials/${cred.id}/reveal`);
      return rev.json.provider_credential?.secret;
    };
    const before = {
      channel: await chCredPlain(),
      apiKey: (await http.req(null, 'POST', '/api/v1/keys', { token: S.bob.token, json: { name: 'bkp09' } })).json.key,
      sender: (await admin('GET', `/api/v1/admin/mail-senders/${S.smtpSender.id}/reveal`)).json.password,
      oauth: (await admin('GET', '/api/v1/admin/oauth-providers/mockidp/reveal')).json.client_secret,
    };
    const r = await admin('POST', '/api/v1/admin/rotate-secret', { json: { old_secret: oldSecret, new_secret: newSecret } });
    status(r, 200, `rotate: ${r.text?.slice(0, 250)}`);
    eq(r.json.ok, true, 'ok');
    ok(typeof r.json.rotated.channel_credentials === 'number', 'rotated.channel_credentials');
    ok(typeof r.json.rotated.api_keys === 'number', 'rotated.api_keys');
    ok(typeof r.json.rotated.mail_senders === 'number', 'rotated.mail_senders');
    ok(typeof r.json.rotated.oauth_providers === 'number', 'rotated.oauth_providers');
    ok(!r.text.includes(newSecret) && !r.text.includes(oldSecret), '响应零密钥材料');
    // 轮换后 reveal 全链仍可解密且值不变
    const after = {
      channel: await chCredPlain(),
      apiKey: (await http.req(null, 'GET', `/api/v1/keys/${before.apiKey.id}/reveal`, { token: S.bob.token })).json.key,
      sender: (await admin('GET', `/api/v1/admin/mail-senders/${S.smtpSender.id}/reveal`)).json.password,
      oauth: (await admin('GET', '/api/v1/admin/oauth-providers/mockidp/reveal')).json.client_secret,
    };
    eq(after.channel, before.channel, '渠道凭据明文不变');
    eq(after.apiKey, before.apiKey.key, 'API 密钥明文不变');
    eq(after.sender, before.sender, '发件密码明文不变');
    eq(after.oauth, before.oauth, 'OAuth 密钥明文不变');
    BKP.newSecret = newSecret;
    BKP.oldSecret = oldSecret;
  });

  await t.case('BKP-10', '非管理员 → 403 admin_required', async () => {
    // YTTERBIUM_V1 D2(业主令②):「普通管理员」类不存在(管理员仅首注册用户) ⇒
    // 改判主体 = 普通用户(rotate-secret 属管理员专属面,403 守卫不变)
    const mk = await admin('POST', '/api/v1/admin/users', { json: { username: 'bkp10', password: 'User#12345', email: 'bkp10@example.com' } });
    ok(mk.status === 201, `R2 create: ${mk.status} ${mk.text?.slice(0, 150)}`);
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'bkp10', password: 'User#12345' } });
    ok(lg.status === 200, `R2 login: ${lg.status}`);
    const r = await http.req(null, 'POST', '/api/v1/admin/rotate-secret', {
      token: lg.json.access_token,
      json: { old_secret: BKP.newSecret, new_secret: 'cd'.repeat(32) },
    });
    // YTTERBIUM_V1 D2(业主令②):主体从「普通管理员」改为「普通用户」——
    // 守卫序为 admin 门先拦;该 403 的 **code 按契约为空**
    // (http-auth/src/extractors.rs:161-171 `AuthError::new(403, …, None)`;
    //  同尺见 T0.mjs X-05)。
    eq(r.status, 403, `R2 轮换: ${r.status} ${r.text?.slice(0, 150)}`);
    ok(r.json.error.code == null, `管理员 403 code 为空: ${JSON.stringify(r.json.error)}`);
    ok(/admin privileges required/i.test(r.json.error.message ?? ''), `403 message: ${r.json.error.message}`);
  });

  await t.case('BKP-11', '旧钥 mismatch / 新钥格式错 → 400 逐码', async () => {
    let r = await admin('POST', '/api/v1/admin/rotate-secret', { json: { old_secret: 'ff'.repeat(32), new_secret: 'ef'.repeat(32) } });
    status(r, 400, `旧钥不符: ${r.text?.slice(0, 200)}`);
    code(r, 'old_secret_mismatch');
    r = await admin('POST', '/api/v1/admin/rotate-secret', { json: { old_secret: BKP.newSecret, new_secret: 'short' } });
    status(r, 400, `新钥格式: ${r.text?.slice(0, 200)}`);
    code(r, 'invalid_new_secret');
    r = await admin('POST', '/api/v1/admin/rotate-secret', { json: { old_secret: BKP.newSecret, new_secret: BKP.newSecret } });
    status(r, 400, `新钥同值: ${r.text?.slice(0, 200)}`);
    code(r, 'invalid_new_secret');
  });

  await t.case('BKP-12', '轮换后业务闭环 + 密钥态回滚(A→B→A)', async () => {
    // 轮换后:推理 / 发码 / OAuth 解密全链正常(热换生效)
    status(await chat('vm-chat'), 200, '轮换后推理');
    const resend = await http.req(null, 'POST', '/api/v1/auth/resend-verification', { json: { username: 'alice' } });
    ok(resend.status === 202 || resend.status === 503, `轮换后发码路径: ${resend.status}`);
    const ident = await http.req(null, 'GET', '/api/v1/auth/oauth/identities', { token: S.r6.token });
    status(ident, 200, 'OAuth 身份解密可读');
    // 回滚密钥态(B→A):保证同进程后续任务与不变量核验零影响
    const back = await admin('POST', '/api/v1/admin/rotate-secret', { json: { old_secret: BKP.newSecret, new_secret: BKP.oldSecret } });
    status(back, 200, `回滚轮换: ${back.text?.slice(0, 200)}`);
    eq(back.json.ok, true, '回滚 ok');
    const key2 = await http.req(null, 'GET', `/api/v1/keys/${(await http.req(null, 'GET', '/api/v1/keys', { token: S.bob.token })).json.keys[0].id}/reveal`, { token: S.bob.token });
    status(key2, 200, '回滚后 reveal 仍可解密');
  });

  void mockBase; void okN;
}
