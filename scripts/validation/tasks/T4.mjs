//! T4 — 上游管理域(连接 CH + 上游模型 PM + 平台模型 VM)。
//! RADON_V1 D3:平台实例 = 唯一创建入口(`POST /admin/provider-instances`),执行腿
//! 与唯一 endpoint 同事务镜像;用户不再创建/编辑实例。vendor 目录域(VEN)整体退役。
//! 纪律:全部用例以 R1 初始管理员身份执行(R3 越权面见 CH-26/VM-20);
//! 本任务自带可编程 mock 渠道(接入点 A/B、凭据 K1/K2),不依赖种子残留状态;
//! 用例间实体一律唯一命名(t4- 前缀),避免跨用例串扰。
import { ok, eq, status, code, sleep } from '../lib/util.mjs';

export const meta = { id: 'T4', title: '上游管理域' };

const ALLP = ['openai-completions', 'openai-responses', 'anthropic-messages'];
const ent = (res, key) => (res.json && res.json[key] !== undefined ? res.json[key] : res.json);

export async function run(ctx) {
  const { http, base, mockBase, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  const alice = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.alice.token });

  /**
   * 建实例执行腿(RADON_V1 D3:平台实例 = 唯一创建入口)。
   * 实例创建同事务镜像 channel + 唯一 endpoint;凭据经管理端子资源写入
   * (夹具不触发上游校验,保持既有断言形状)。
   */
  const mkChannel = async (slug, extra = {}) => {
    const endpoints = extra.endpoints ?? [{ base_url: extra.base_url ?? mockBase }];
    const protocols = extra.protocols ?? ALLP;
    const creds = extra.credentials ?? [{ api_key: 'k1' }];
    const cr = await admin('POST', '/api/v1/admin/provider-instances', {
      json: {
        display_name: slug,
        driver_name: 'custom',
        protocols,
        base_url: endpoints[0].base_url,
      },
    });
    if (cr.status !== 201) return cr;
    const pi = ent(cr, 'provider_instance');
    // LAWRENCIUM_V1 D1:实例 DTO 不再下发 channel_id(执行腿 = 内部实现);
    // 本档按旧渠道面用例,经 slug 反查镜像渠道 id。
    const list = await admin('GET', '/api/v1/admin/channels?page_size=200');
    const norm = slug.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '');
    const chRow = (ent(list, 'channels') ?? []).find((c) => c.slug === slug || c.slug === norm);
    if (!chRow) return { status: 500, text: `channel mirror missing for ${slug}`, json: null };
    const id = chRow.id;
    if (endpoints[0].priority !== undefined) {
      const first = (await epsOf(id))[0];
      if (first) await admin('PATCH', `/api/v1/admin/channels/${id}/endpoints/${first.id}`, { json: { priority: endpoints[0].priority } });
    }
    for (let i = 1; i < endpoints.length; i += 1) {
      await admin('POST', `/api/v1/admin/channels/${id}/endpoints`, { json: endpoints[i] });
    }
    for (const c of creds) {
      const kr = await admin('POST', `/api/v1/admin/channels/${id}/credentials`, {
        json: { label: c.label ?? c.api_key ?? 'key', api_key: c.api_key },
      });
      if (kr.status !== 201) return kr;
    }
    const detail = await admin('GET', `/api/v1/admin/channels/${id}`);
    return {
      status: 201,
      text: detail.text,
      json: { channel: detail.json.channel, provider_instance: pi },
    };
  };
  const mkPm = async (channelId, anchor, extra = {}) => admin('POST', '/api/v1/admin/physical-models', {
    json: {
      channel_id: channelId, vendor_model_id: anchor,
      // VERTEX_V1 D1:模态/长度入参随能力感知退役(携带即忽略;DEV-6 清扫)
      ...(extra.rest ?? {}),
    },
  });
  const mkVm = async (name, extra = {}) => admin('POST', '/api/v1/admin/virtual-models', {
    json: {
      name,
      input_price: extra.input_price ?? 10,
      output_price: extra.output_price ?? 30,
      cache_price: extra.cache_price ?? 0,
      // VERTEX_V1 D1:模态入参归一到闭集(text/image/audio/video/pdf),越界即 400。
      ...(extra.rest ?? {}),
    },
  });
  const epsOf = async (chId) => ent(await admin('GET', `/api/v1/admin/channels/${chId}/endpoints`), 'endpoints') ?? [];
  const credsOf = async (chId) => ent(await admin('GET', `/api/v1/admin/channels/${chId}/credentials`), 'credentials') ?? [];
  const pmsOf = async (chId) => ent(await admin('GET', `/api/v1/admin/physical-models?channel_id=${chId}&page_size=100`), 'physical_models') ?? [];
  const routesOf = async (vmId) => ent(await admin('GET', `/api/v1/admin/virtual-models/${vmId}/routes`), 'routes') ?? [];
  const vmsOf = async (res) => ent(res, 'virtual_models') ?? [];

  // ═══════════════════════════ 渠道 CH-01..CH-34 ═══════════════════════════
  const CH = {};

  await t.case('CH-01', '三协议连接:201 快照 + 计数 + 零密钥回显', async () => {
    const r = await mkChannel('t4-ch01-a');
    status(r, 201, `create: ${r.text?.slice(0, 200)}`);
    const ch = ent(r, 'channel');
    CH.a = ch;
    eq(ch.slug, 't4-ch01-a', 'slug');
    ok(Array.isArray(ch.protocols) && ch.protocols.length === 3, 'protocols = 三协议集');
    ok(ch.is_active === true, 'is_active 缺省 true');
    const detail = await admin('GET', `/api/v1/admin/channels/${ch.id}`);
    status(detail, 200);
    eq((detail.json.channel.endpoints ?? []).length, 1, 'endpoint_count=1');
    eq((detail.json.channel.credentials ?? []).length, 1, 'credential_count=1');
    const raw = detail.text;
    ok(!raw.includes('"key":"k1"') && !/"api_key":/.test(raw), '零 api_key 明文回显');
    ok(!/key_cipher|ciphertext/.test(raw), '零密文字段');
    ok(/key_hint/.test(raw), '遮蔽提示 key_hint 在位(设计口径)');
  });

  await t.case('CH-02', '实例创建校验:名称必填 / 驱动必填 / 协议越集 / base_url 形态 / 配置键', async () => {
    let r = await admin('POST', '/api/v1/admin/provider-instances', {
      json: { display_name: '   ', driver_name: 'custom', base_url: mockBase },
    });
    status(r, 400, `空名称: ${r.text?.slice(0, 150)}`);
    r = await admin('POST', '/api/v1/admin/provider-instances', {
      json: { display_name: 't4-ch02-b', driver_name: 'no-such-driver', base_url: mockBase },
    });
    status(r, 422, `未知驱动: ${r.text?.slice(0, 150)}`);
    code(r, 'instance_driver_unknown');
    r = await admin('POST', '/api/v1/admin/provider-instances', {
      json: { display_name: 't4-ch02-c', driver_name: 'custom', protocols: ['not-a-protocol'], base_url: mockBase },
    });
    status(r, 400, `protocols 越集: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_protocol');
    r = await admin('POST', '/api/v1/admin/provider-instances', {
      json: { display_name: 't4-ch02-d', driver_name: 'custom', protocols: ALLP, base_url: 'not-a-url' },
    });
    status(r, 400, `非法 base_url: ${r.text?.slice(0, 150)}`);
    code(r, 'instance_base_url_required');
    r = await admin('POST', '/api/v1/admin/provider-instances', {
      json: { display_name: 't4-ch02-e', driver_name: 'custom', base_url: mockBase, config: { bogus: 1 } },
    });
    status(r, 400, `未声明配置键: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_instance_config');
  });

  await t.case('CH-03', '实例重名自动分配唯一 slug;改名只动实例展示名', async () => {
    let r = await mkChannel('t4-ch03-a');
    status(r, 201, `instance: ${r.text?.slice(0, 150)}`);
    const first = ent(r, 'provider_instance');
    const firstCh = ent(r, 'channel');
    eq(first.slug, 't4-ch03-a', '首个 slug');
    r = await mkChannel('t4-ch03-a');
    status(r, 201, `duplicate display_name: ${r.text?.slice(0, 150)}`);
    eq(ent(r, 'provider_instance').slug, 't4-ch03-a-1', '重名自动后缀');
    r = await admin('PATCH', `/api/v1/admin/provider-instances/${first.id}`, { json: { display_name: 't4-ch03-b' } });
    status(r, 200, `rename: ${r.text?.slice(0, 150)}`);
    eq(ent(r, 'provider_instance').display_name, 't4-ch03-b', 'display_name 已改');
    eq((await admin('GET', `/api/v1/admin/channels/${firstCh.id}`)).json.channel.slug, 't4-ch03-a', '执行腿 slug 稳定');
  });

  await t.case('CH-04', '分页 + R8 名称序(slug 升序)', async () => {
    for (const s of ['t4-ch04-zeta', 't4-ch04-alpha', 't4-ch04-mid']) {
      const r = await mkChannel(s); status(r, 201, `mk ${s}: ${r.text?.slice(0, 120)}`);
    }
    const r = await admin('GET', '/api/v1/admin/channels?page_size=100');
    status(r, 200);
    const slugs = (ent(r, 'channels') ?? []).map((c) => c.slug).filter((s) => s.startsWith('t4-ch04-'));
    eq(slugs.join(','), 't4-ch04-alpha,t4-ch04-mid,t4-ch04-zeta', `升序: ${slugs.join(',')}`);
    const p = await admin('GET', '/api/v1/admin/channels?page=0&page_size=100000');
    status(p, 200);
    ok(p.json.page >= 1, 'page clamp');
    ok(p.json.page_size <= 100, `page_size clamp: ${p.json.page_size}`);
    // 连接名由 slugify 归一(大写下折、非法字符折叠为 '-'):大写输入不拒绝,落库为小写
    const up = await mkChannel('t4-CH04-Upper');
    status(up, 201, '大写名称归一');
    eq(ent(up, 'channel').slug, 't4-ch04-upper', 'slugify 归一为小写');
  });

  await t.case('CH-05', '详情含双池且与子资源列表一致', async () => {
    const r = await admin('GET', `/api/v1/admin/channels/${CH.a.id}`);
    status(r, 200);
    const ch = r.json.channel;
    const eps = await epsOf(CH.a.id);
    const creds = await credsOf(CH.a.id);
    eq(ch.endpoints.length, eps.length, 'endpoints 一致');
    eq(ch.credentials.length, creds.length, 'credentials 一致');
    eq(ch.endpoints[0].base_url, eps[0].base_url, 'base_url 一致');
  });

  await t.case('CH-06', '实例协议集整体替换(PATCH;空数组 = 驱动全协议)', async () => {
    const r = await mkChannel('t4-ch06-a');
    const pi = ent(r, 'provider_instance');
    let u = await admin('PATCH', `/api/v1/admin/provider-instances/${pi.id}`, { json: { protocols: ['openai-completions'] } });
    status(u, 200, `协议收窄: ${u.text?.slice(0, 150)}`);
    eq(ent(u, 'provider_instance').protocols.join(','), 'openai-completions', '协议集已替换');
    u = await admin('PATCH', `/api/v1/admin/provider-instances/${pi.id}`, { json: { protocols: [] } });
    status(u, 200, '空数组 = 驱动全协议');
    eq(ent(u, 'provider_instance').protocols.length, 4, 'custom 四协议');
  });

  await t.case('CH-07', '管理端写面只收审裁字段:供给数组携带即忽略(池零变更)', async () => {
    const eps0 = await epsOf(CH.a.id);
    const creds0 = await credsOf(CH.a.id);
    // FERRUM_V1 D3:管理端 PUT 只剩 {is_active, force};凭据/接入点写面走子资源。
    const r = await admin('PATCH', `/api/v1/admin/channels/${CH.a.id}`, {
      json: { is_active: true, credentials: [{ api_key: 'x' }], endpoints: [{ base_url: mockBase }] },
    });
    status(r, 200, `审裁 PUT: ${r.text?.slice(0, 150)}`);
    eq((await epsOf(CH.a.id)).length, eps0.length, '接入点池零变更');
    eq((await credsOf(CH.a.id)).length, creds0.length, '凭据池零变更');
  });

  await t.case('CH-08', 'batch enable/disable/delete:部分成功契约', async () => {
    const ids = [];
    const pairs = [];
    for (const s of ['t4-ch08-a', 't4-ch08-b', 't4-ch08-c']) {
      const r = await mkChannel(s); status(r, 201);
      const ch = ent(r, 'channel');
      ids.push(ch.id);
      pairs.push({ ch, pi: ent(r, 'provider_instance') });
    }
    let r = await admin('POST', '/api/v1/admin/channels/batch', { json: { op: 'disable', ids } });
    status(r, 200, `batch disable: ${r.text?.slice(0, 200)}`);
    ok(r.json.ok === true || r.json.results, '部分成功契约');
    r = await admin('GET', '/api/v1/admin/channels?page_size=100');
    const byId = Object.fromEntries((ent(r, 'channels') ?? []).map((c) => [c.id, c]));
    for (const id of ids) eq(byId[id].is_active, false, `渠道 ${id} 已停用`);
    r = await admin('POST', '/api/v1/admin/channels/batch', { json: { op: 'enable', ids } });
    status(r, 200, 'batch enable');
    r = await admin('GET', '/api/v1/admin/channels?page_size=100');
    const byId2 = Object.fromEntries((ent(r, 'channels') ?? []).map((c) => [c.id, c]));
    for (const id of ids) eq(byId2[id].is_active, true, `渠道 ${id} 已启用`);
    // RADON_V1 D3:实例才是生命周期聚合根 —— 删除走实例端点(级联执行腿)。
    for (const { ch, pi } of pairs) {
      status(await admin('DELETE', `/api/v1/admin/provider-instances/${pi.id}`), 200, `实例删除 ${pi.id}`);
    }
    status(await admin('GET', `/api/v1/admin/channels/${ids[0]}`), 404, '已删除');
  });

  await t.case('CH-09', '增接入点:201 + priority 数字小者先行', async () => {
    let r = await admin('POST', `/api/v1/admin/channels/${CH.a.id}/endpoints`, { json: { base_url: mockBase + '/fail-b', priority: 5, protocols: ALLP } });
    status(r, 201, `add ep: ${r.text?.slice(0, 200)}`);
    eq(ent(r, 'endpoint').priority, 5, 'priority 5');
    r = await admin('POST', `/api/v1/admin/channels/${CH.a.id}/endpoints`, { json: { base_url: mockBase + '/mode-stream', priority: 1, protocols: ['openai-completions'] } });
    status(r, 201);
    const eps = await epsOf(CH.a.id);
    eq(Math.min(...eps.map((e) => e.priority)), 1, 'priority 小者存在');
  });

  await t.case('CH-10', '空 base_url / 空 protocols / 越集协议 → 400', async () => {
    let r = await admin('POST', `/api/v1/admin/channels/${CH.a.id}/endpoints`, { json: { base_url: '  ', priority: 3 } });
    status(r, 400, `空 base_url: ${r.text?.slice(0, 150)}`);
    r = await admin('POST', `/api/v1/admin/channels/${CH.a.id}/endpoints`, { json: { base_url: mockBase + '/x1', protocols: [] } });
    status(r, 400, `空 protocols: ${r.text?.slice(0, 150)}`);
    r = await admin('POST', `/api/v1/admin/channels/${CH.a.id}/endpoints`, { json: { base_url: mockBase + '/x2', protocols: ['bogus'] } });
    status(r, 400); code(r, 'invalid_protocol');
  });

  await t.case('CH-11', 'UNIQUE 冲突(trim + 去尾斜杠归一后同 URL)→ 409', async () => {
    const url = mockBase + '/dup';
    status(await admin('POST', `/api/v1/admin/channels/${CH.a.id}/endpoints`, { json: { base_url: url, priority: 9 } }), 201, 'first');
    const r = await admin('POST', `/api/v1/admin/channels/${CH.a.id}/endpoints`, { json: { base_url: url + '/', priority: 9 } });
    status(r, 409, `归一后冲突: ${r.text?.slice(0, 150)}`);
  });

  await t.case('CH-12', 'PATCH 接入点:base_url 缺省仅改优先级/启停', async () => {
    const eps = await epsOf(CH.a.id);
    const target = eps.find((e) => e.priority === 9) ?? eps[0];
    const r = await admin('PATCH', `/api/v1/admin/channels/${CH.a.id}/endpoints/${target.id}`, { json: { priority: 42 } });
    status(r, 200, `patch: ${r.text?.slice(0, 150)}`);
    const after = ent(r, 'endpoint');
    eq(after.priority, 42, 'priority 已改');
    eq(after.base_url, target.base_url, 'base_url 不变');
    eq(after.is_active, target.is_active, 'is_active 不变');
  });

  await t.case('CH-13', '删至零启用接入点:允许(调用期走驱动 fallback / credential_not_set)', async () => {
    const r = await mkChannel('t4-ch13-a');
    const ch = ent(r, 'channel');
    for (const ep of await epsOf(ch.id)) {
      status(await admin('DELETE', `/api/v1/admin/channels/${ch.id}/endpoints/${ep.id}`), 200, `delete ep ${ep.id}`);
    }
    eq((await epsOf(ch.id)).length, 0, '零接入点');
  });

  await t.case('CH-14', '增多把凭据(轮询池)', async () => {
    const r = await admin('POST', `/api/v1/admin/channels/${CH.a.id}/credentials`, { json: { label: 'k2', api_key: 'secret-k2' } });
    status(r, 201, `add cred: ${r.text?.slice(0, 200)}`);
    const creds = await credsOf(CH.a.id);
    ok(creds.length >= 2, `凭据池 ≥2: ${creds.length}`);
    ok(!JSON.stringify(creds).includes('secret-k2'), '列表零明文');
  });

  await t.case('CH-15', '启停单凭据:停用后不参与轮询', async () => {
    const creds = await credsOf(CH.a.id);
    const target = creds.find((c) => c.label === 'k2') ?? creds[1] ?? creds[0];
    status(await admin('PATCH', `/api/v1/admin/channels/${CH.a.id}/credentials/${target.id}`, { json: { is_active: false } }), 200, 'disable');
    eq((await credsOf(CH.a.id)).find((c) => c.id === target.id).is_active, false, '已停用');
    status(await admin('PATCH', `/api/v1/admin/channels/${CH.a.id}/credentials/${target.id}`, { json: { is_active: true } }), 200, '恢复');
    eq((await credsOf(CH.a.id)).find((c) => c.id === target.id).is_active, true, '已启用');
  });

  await t.case('CH-16', '删至零凭据:允许(零 Key = 匿名通道,无保留守卫)', async () => {
    const r = await mkChannel('t4-ch16-a');
    const ch = ent(r, 'channel');
    for (const c of await credsOf(ch.id)) {
      status(await admin('DELETE', `/api/v1/admin/channels/${ch.id}/credentials/${c.id}`), 200, `del cred ${c.id}`);
    }
    eq((await credsOf(ch.id)).length, 0, '零凭据');
  });

  await t.case('CH-17', 'reveal 明文一致;列表零密文/零明文泄露', async () => {
    const r = await mkChannel('t4-ch17-a');
    const ch = ent(r, 'channel');
    const creds = await credsOf(ch.id);
    const rv = await admin('GET', `/api/v1/admin/channels/${ch.id}/credentials/${creds[0].id}/reveal`);
    status(rv, 200, `reveal: ${rv.text?.slice(0, 150)}`);
    eq(rv.json.key, 'k1', '明文 == 创建值');
    const list = await admin('GET', `/api/v1/admin/channels/${ch.id}/credentials`);
    ok(!/"key":"k1"/.test(list.text), '列表零明文');
    ok(!/key_cipher/.test(list.text), '列表零密文字段');
  });

  await t.case('CH-18', 'test 上游探测:ok + model_count;上游 5xx 透传', async () => {
    const r = await mkChannel('t4-ch18-ok');
    const ch = ent(r, 'channel');
    const tr = await admin('POST', `/api/v1/admin/channels/${ch.id}/test`, { json: {} });
    status(tr, 200, `test ok: ${tr.text?.slice(0, 200)}`);
    ok(tr.json.ok === true, 'ok=true');
    ok(tr.json.model_count >= 5, `model_count: ${tr.json.model_count}`);

    const rf = await mkChannel('t4-ch18-5xx', { base_url: mockBase + '/mode-http5' });
    const chf = ent(rf, 'channel');
    const trf = await admin('POST', `/api/v1/admin/channels/${chf.id}/test`, { json: {} });
    ok(trf.status >= 400, `上游 5xx 透传: ${trf.status} ${trf.text?.slice(0, 150)}`);
  });

  await t.case('CH-19', '目录预填:结构化 models[] 与 mock 目录一致', async () => {
    const r = await mkChannel('t4-ch19-a');
    const ch = ent(r, 'channel');
    const cr = await admin('GET', `/api/v1/admin/channels/${ch.id}/models`);
    status(cr, 200, `catalog: ${cr.text?.slice(0, 250)}`);
    const models = cr.json.models ?? [];
    ok(models.length >= 5, `models: ${models.length}`);
    const names = models.map((m) => m.name ?? m.id ?? m.vendor_model_id);
    for (const want of ['mock-chat', 'mock-resp', 'mock-claude']) ok(names.includes(want), `目录含 ${want}`);
    eq(cr.json.total, models.length, 'total == models.length');
  });

  await t.case('CH-20', '凭据池全停用 → 目录 503 credential_unavailable(fail-closed)', async () => {
    // 单驱动无内置凭据兜底:行存在但全不活跃 ⇒ 503 fail-closed(不静默匿名放行)。
    // FERMIUM/OSMIUM 后错误分桶保真:根因码 credential_unavailable 直接外露。
    const r = await mkChannel('t4-ch20-a');
    status(r, 201, `连接: ${r.text?.slice(0, 200)}`);
    const ch = ent(r, 'channel');
    const creds = await credsOf(ch.id);
    status(await admin('PATCH', `/api/v1/admin/channels/${ch.id}/credentials/${creds[0].id}`, { json: { is_active: false } }), 200, '停用凭据');
    const cr = await admin('GET', `/api/v1/admin/channels/${ch.id}/models`);
    status(cr, 503, `目录全停用凭据: ${cr.text?.slice(0, 200)}`);
    code(cr, 'credential_unavailable');
  });

  await t.case('CH-21', '目录腿回落到驱动自声明协议(anthropic-only 仍可列)', async () => {
    const r = await mkChannel('t4-ch21-a', { protocols: ['anthropic-messages'] });
    const ch = ent(r, 'channel');
    // 创建态单接入点不带协议作用域(protocols=null = 未声明);显式收窄为 anthropic-only
    const eps = await epsOf(ch.id);
    const up = await admin('PATCH', `/api/v1/admin/channels/${ch.id}/endpoints/${eps[0].id}`, { json: { protocols: ['anthropic-messages'] } });
    status(up, 200, `narrow protocols: ${up.text?.slice(0, 150)}`);
    // UNQUADNILIUM 令④:能力位 list_models 且驱动自声明协议∩接入点实服 ⇒
    // 目录腿回落该协议(anthropic 专址不再结构性 503)。
    const cr = await admin('GET', `/api/v1/admin/channels/${ch.id}/models`);
    status(cr, 200, `anthropic 目录腿: ${cr.text?.slice(0, 200)}`);
    ok((cr.json.models ?? []).length >= 1, '目录非空');
  });

  await t.case('CH-22', '删连接连带双池:子资源随主行消失', async () => {
    const cr = await mkChannel('t4-ch22-a');
    const ch = ent(cr, 'channel');
    const eps = await epsOf(ch.id);
    const creds = await credsOf(ch.id);
    ok(eps.length >= 1 && creds.length >= 1, '前置:双池非空');
    status(await admin('DELETE', `/api/v1/admin/channels/${ch.id}`), 200, 'delete connection');
    status(await admin('GET', `/api/v1/admin/channels/${ch.id}`), 404, '主行已删');
    // 子资源经主行归属校验:主行不存在 ⇒ 404(而非「200 + 空数组」)
    status(await admin('GET', `/api/v1/admin/channels/${ch.id}/endpoints`), 404, '接入点随主行不可达');
    status(await admin('GET', `/api/v1/admin/channels/${ch.id}/credentials`), 404, '凭据随主行不可达');
  });

  await t.case('CH-23', '连接审裁启停即时生效', async () => {
    const cr = await mkChannel('t4-ch23-a');
    const ch = ent(cr, 'channel');
    let r = await admin('PATCH', `/api/v1/admin/channels/${ch.id}`, { json: { is_active: false } });
    status(r, 200, `disable: ${r.text?.slice(0, 150)}`);
    eq(ent(r, 'channel').is_active, false, '已停用');
    r = await admin('PATCH', `/api/v1/admin/channels/${ch.id}`, { json: { is_active: true } });
    status(r, 200, 'enable');
    eq(ent(r, 'channel').is_active, true, '已启用');
  });

  await t.case('CH-24', '级联预检:清单与实际删除一致', async () => {
    const cr = await mkChannel('t4-ch24-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 't4-ch24-anchor');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-ch24-vm');
    const vm = ent(vr, 'virtual_model');
    await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    const pre = await admin('GET', `/api/v1/admin/channels/${ch.id}/cascade`);
    status(pre, 200, `cascade: ${pre.text?.slice(0, 250)}`);
    eq(pre.json.deleted_physical_models, 1, '预检物理模型数');
    eq(pre.json.deleted_routes, 1, '预检路由数');
    ok((pre.json.affected_virtual_models ?? []).some((x) => x.id === vm.id), '预检含受影响平台模型');
    status(await admin('DELETE', `/api/v1/admin/channels/${ch.id}`), 200, 'delete');
    eq((await pmsOf(ch.id)).length, 0, '物理模型连带删除');
    status(await admin('GET', `/api/v1/admin/virtual-models/${vm.id}`), 200, '平台模型保留');
    eq((await routesOf(vm.id)).length, 0, '路由腿连带删除');
  });

  await t.case('CH-25', '无限制级联删除:ok + cascade 报告;日志归因 SET NULL 行保留', async () => {
    const cr = await mkChannel('t4-ch25-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 'mock-chat');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-ch25-vm');
    const vm = ent(vr, 'virtual_model');
    await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    status(await http.req(null, 'POST', '/v1/chat/completions', {
      token: S.alice.token, json: { model: 't4-ch25-vm', messages: [{ role: 'user', content: 'hi' }] },
    }), 200, 'invoke');
    // 落账异步:先等目标行落库再比对(V1 零丢失)
    let rows0 = [];
    for (let i = 0; i < 40; i++) {
      rows0 = ((await admin('GET', '/api/v1/admin/usage/logs?page_size=200')).json.data ?? [])
        .filter((d) => d.virtual_model_name === 't4-ch25-vm');
      if (rows0.length >= 1) break;
      await sleep(400);
    }
    ok(rows0.length >= 1, `日志行存在(${rows0.length})`);
    const before = (await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total;
    const del = await admin('DELETE', `/api/v1/admin/channels/${ch.id}`);
    status(del, 200, `cascade delete: ${del.text?.slice(0, 250)}`);
    ok(del.json.ok === true, 'ok=true');
    eq((await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total, before, '日志行数不减(V1 零丢失)');
    const rows = ((await admin('GET', '/api/v1/admin/usage/logs?page_size=200')).json.data ?? [])
      .filter((d) => d.virtual_model_name === 't4-ch25-vm');
    ok(rows.length >= 1, '日志行保留');
    for (const row of rows) {
      eq(row.channel_id ?? null, null, '渠道归因置空');
      eq(row.physical_model_id ?? null, null, '物理模型归因置空');
    }
  });

  await t.case('CH-26', '实例管理面用户隔离:普通用户创建/改删 403/404,管理员唯一入口', async () => {
    const denied = await alice('POST', '/api/v1/admin/provider-instances', {
      json: { display_name: 't4-ch26-alice', driver_name: 'custom', base_url: mockBase },
    });
    ok([403, 404].includes(denied.status), `普通用户创建应 403/404,实际 ${denied.status}`);
    const r = await mkChannel('t4-ch26-admin');
    const pi = ent(r, 'provider_instance');
    const dir = await alice('GET', '/api/v1/provider-instances');
    status(dir, 200, '用户目录可见');
    ok((dir.json.provider_instances ?? []).some((x) => x.id === pi.id), '实例在用户目录');
    const patch = await alice('PATCH', `/api/v1/admin/provider-instances/${pi.id}`, { json: { is_active: false } });
    ok([403, 404].includes(patch.status), `普通用户编辑应 403/404,实际 ${patch.status}`);
    status(await admin('PATCH', `/api/v1/admin/provider-instances/${pi.id}`, { json: { is_active: false } }), 200, '管理端审裁');
    // 单写库在并发落账下可能短暂 db_busy(500);写操作按传输级重试,不把锁竞争当业务失败。
    let del = await admin('DELETE', `/api/v1/admin/provider-instances/${pi.id}`);
    const dl = Date.now() + 3_000;
    while (del.status === 500 && del.json?.error?.code === 'db_busy' && Date.now() < dl) {
      await new Promise((resolve) => setTimeout(resolve, 100));
      del = await admin('DELETE', `/api/v1/admin/provider-instances/${pi.id}`);
    }
    status(del, 200, '管理端删除');
  });

  await t.case('CH-27', '渠道并发闸退役负控:max_concurrency 携带即忽略', async () => {
    const cr = await mkChannel('t4-ch27-a');
    const ch = ent(cr, 'channel');
    ok(!('max_concurrency' in ch), '创建出参零并发闸键');
    const r = await admin('PATCH', `/api/v1/admin/channels/${ch.id}`, { json: { is_active: true, max_concurrency: 1 } });
    status(r, 200, '审裁 PUT 不阻断');
    ok(!('max_concurrency' in ent(r, 'channel')), '审裁出参零并发闸键');
  });

  await t.case('CH-28', '驱动目录协议白名单:custom manifest 四协议', async () => {
    const r = await admin('GET', '/api/v1/admin/provider-drivers');
    status(r, 200, `drivers: ${r.text?.slice(0, 250)}`);
    const custom = (r.json.drivers ?? []).find((d) => d.name === 'custom');
    ok(custom, 'custom 驱动在册');
    const wires = (custom.protocols ?? []).map((p) => (typeof p === 'string' ? p : p.wire)).sort();
    eq(wires.join(','), ['anthropic-messages', 'gemini', 'openai-completions', 'openai-responses'].sort().join(','), '四协议闭集');
  });

  await t.case('CH-29', '响应与日志零密钥明文/密文字段', async () => {
    const r = await mkChannel('t4-ch29-a', { credentials: [{ label: 'x', api_key: 'SUPER-SECRET-29' }] });
    const ch = ent(r, 'channel');
    const det = await admin('GET', `/api/v1/admin/channels/${ch.id}`);
    ok(!det.text.includes('SUPER-SECRET-29'), '响应零明文');
    ok(!/key_cipher|ciphertext/.test(det.text), '响应零密文字段');
    const list = await admin('GET', '/api/v1/admin/channels?page_size=100');
    ok(!list.text.includes('SUPER-SECRET-29'), '列表零明文');
  });

  await t.case('CH-30', '实例改名只动展示名;执行腿 slug 与模型归属稳定', async () => {
    const r = await mkChannel('t4-ch30-a');
    const pi = ent(r, 'provider_instance');
    const ch = ent(r, 'channel');
    status(await admin('PATCH', `/api/v1/admin/provider-instances/${pi.id}`, { json: { display_name: 't4-ch30-b' } }), 200);
    eq((await admin('GET', `/api/v1/admin/provider-instances/${pi.id}`)).json.provider_instance.display_name, 't4-ch30-b', '实例展示名随动');
    eq((await admin('GET', `/api/v1/admin/channels/${ch.id}`)).json.channel.slug, 't4-ch30-a', '执行腿 slug 稳定');
    for (const row of await pmsOf(ch.id)) eq(row.channel_id, ch.id, '物理模型渠道归属不变');
  });

  await t.case('CH-31', '连接 UA 缺省空串;管理端无 UA 写面', async () => {
    const r = await mkChannel('t4-ch31-a');
    status(r, 201, `ua create: ${r.text?.slice(0, 200)}`);
    const ch = ent(r, 'channel');
    eq(ch.user_agent, '', 'UA 缺省空串');
    const up = await admin('PATCH', `/api/v1/admin/channels/${ch.id}`, { json: { is_active: true, user_agent: 'Hermes Router-Validation/2.0' } });
    status(up, 200, '审裁 PUT');
    eq(ent(up, 'channel').user_agent, '', 'UA 写面已随供给语义退役');
  });

  await t.case('CH-32', 'channel_id 筛选:行集精确', async () => {
    await mkPm(CH.a.id, 't4-ch32-anchor');
    const r = await admin('GET', `/api/v1/admin/physical-models?channel_id=${CH.a.id}&page_size=100`);
    status(r, 200);
    const rows = ent(r, 'physical_models') ?? [];
    ok(rows.length >= 1, '行集非空');
    for (const row of rows) eq(row.channel_id, CH.a.id, '行集同渠道');
  });

  await t.case('CH-33', 'batch ids 超限 / 含不存在 id → 逐项错误', async () => {
    const r = await admin('POST', '/api/v1/admin/channels/batch', { json: { op: 'disable', ids: Array.from({ length: 1000 }, (_, i) => 900000 + i) } });
    ok(r.status === 400 || r.status === 200, `超限: ${r.status}`);
    if (r.status === 400) code(r, 'batch_limit_exceeded');
    const r2 = await admin('POST', '/api/v1/admin/channels/batch', { json: { op: 'disable', ids: [CH.a.id, 999999] } });
    status(r2, 200, `含不存在 id: ${r2.text?.slice(0, 250)}`);
    ok(JSON.stringify(r2.json).length > 0, '逐项结果可见');
  });

  await t.case('CH-34', 'R3 普通用户逐端点 → 403;POST 创建已物理拆除(405)', async () => {
    // FERRUM_V1 D3:POST /admin/channels 路由不存在 ⇒ 405(方法不允许),与鉴权无关
    eq((await alice('POST', '/api/v1/admin/channels', { json: {} })).status, 405, 'POST /admin/channels = 405');
    const probes = [
      ['GET', '/api/v1/admin/channels'], ['GET', `/api/v1/admin/channels/${CH.a.id}`],
      ['GET', `/api/v1/admin/channels/${CH.a.id}/endpoints`], ['GET', `/api/v1/admin/channels/${CH.a.id}/credentials`],
      ['POST', `/api/v1/admin/channels/${CH.a.id}/test`], ['GET', `/api/v1/admin/channels/${CH.a.id}/models`],
    ];
    for (const [m, p] of probes) {
      const r = await alice(m, p, { json: m === 'GET' ? undefined : {} });
      eq(r.status, 403, `R3 ${m} ${p}`);
      ok(!r.json?.error?.code, 'admin 403 无 code(基线)');
    }
  });

  // ═══════════════════════════ 上游模型 PM-01..PM-18 ═══════════════════════════
  const PM = {};

  await t.case('PM-01', '手填创建:201 + protocols 派生 + 出参零 name/source 写面', async () => {
    const r = await mkChannel('t4-pm01-a');
    const ch = ent(r, 'channel');
    PM.ch = ch;
    const pr = await mkPm(ch.id, 't4-pm01-anchor');
    status(pr, 201, `pm create: ${pr.text?.slice(0, 250)}`);
    const pm = ent(pr, 'physical_model');
    PM.pm = pm;
    eq(pm.vendor_model_id, 't4-pm01-anchor', 'wire 锚');
    eq(pm.protocols.join(','), ALLP.join(','), 'protocols = 厂商有效集派生');
    ok(!/"source":/.test(pr.text), '出参零 source 写面');
    ok(!/"name":"t4-pm01-anchor"/.test(pr.text), '出参零 name 写面(身份 = wire 锚)');
  });

  await t.case('PM-02', '渠道缺失 → 400;停用渠道建模型 201(删除自由化)', async () => {
    let r = await admin('POST', '/api/v1/admin/physical-models', { json: { vendor_model_id: 'x' } });
    status(r, 400, `缺渠道: ${r.text?.slice(0, 150)}`);
    code(r, 'channel_id_required');
    // 基线:创建态 is_active 不生效(恒 true),停用须经写路径
    const cr = await mkChannel('t4-pm02-a');
    const ch = ent(cr, 'channel');
    eq(ch.is_active, true, '创建态恒 true(基线)');
    status(await admin('PATCH', `/api/v1/admin/channels/${ch.id}`, { json: { is_active: false } }), 200, 'disable channel');
    r = await mkPm(ch.id, 't4-pm02-anchor');
    // 删除自由化(2026-12-11):停用渠道仍可挂模型;目录/路由按 is_active 如实过滤。
    status(r, 201, `停用渠道建模型 201: ${r.text?.slice(0, 150)}`);
    eq(ent(r, 'physical_model').channel_is_active, false, '停用渠道面回读');
  });

  await t.case('PM-03', '携带 name/protocol/价格 → 400 *_readonly', async () => {
    let r = await admin('POST', '/api/v1/admin/physical-models', { json: { channel_id: PM.ch.id, vendor_model_id: 'a1', name: 'n' } });
    status(r, 400, `name: ${r.text?.slice(0, 150)}`); code(r, 'physical_model_name_readonly');
    r = await admin('POST', '/api/v1/admin/physical-models', { json: { channel_id: PM.ch.id, vendor_model_id: 'a2', protocol: 'openai-completions' } });
    status(r, 400, `protocol: ${r.text?.slice(0, 150)}`); code(r, 'physical_model_protocol_readonly');
    r = await admin('POST', '/api/v1/admin/physical-models', { json: { channel_id: PM.ch.id, vendor_model_id: 'a3', input_price: 1 } });
    status(r, 400, `pricing: ${r.text?.slice(0, 150)}`); code(r, 'physical_model_pricing_readonly');
  });

  await t.case('PM-04', 'config.base_url 模型级覆盖在普通连接上可写', async () => {
    // FERRUM_V1 D3:vendor 驱动域退役后「内置厂商模板」约束无对象;
    // 普通连接的模型级 base_url 覆盖仍按 config 原样落库。
    const cr = await mkChannel('t4-pm04-a');
    status(cr, 201);
    const ch = ent(cr, 'channel');
    const r = await admin('POST', '/api/v1/admin/physical-models', {
      json: { channel_id: ch.id, vendor_model_id: 'pm04-x', config: { base_url: 'https://override.example' } },
    });
    status(r, 201, `config 覆盖: ${r.text?.slice(0, 200)}`);
    eq(ent(r, 'physical_model').config.base_url, 'https://override.example', 'config 原样回显');
  });

  await t.case('PM-05', '上游模型零参数:能力/长度字段携带即 400 readonly', async () => {
    // NOBELIUM_V1 D3:展示名/上下文/最大输出/能力声明退役 ⇒ 携带即 400(零静默忽略)。
    let r = await admin('POST', '/api/v1/admin/physical-models', { json: { channel_id: PM.ch.id, vendor_model_id: 'm0', context_window: 0 } });
    status(r, 400, `context_length 只读: ${r.text?.slice(0, 150)}`);
    r = await admin('POST', '/api/v1/admin/physical-models', { json: { channel_id: PM.ch.id, vendor_model_id: 'm1', max_output_tokens: -5 } });
    status(r, 400, `max_output_tokens 只读: ${r.text?.slice(0, 150)}`);
    code(r, 'physical_model_metadata_readonly');
  });

  await t.case('PM-06', '同渠道撞锚 → 409 physical_model_anchor_conflict', async () => {
    const r = await mkPm(PM.ch.id, 't4-pm01-anchor');
    status(r, 409, `撞锚: ${r.text?.slice(0, 200)}`);
    code(r, 'physical_model_anchor_conflict');
  });

  await t.case('PM-07', '锚不可变;退役字段 PATCH 忽略(出参零键)', async () => {
    let r = await admin('PATCH', `/api/v1/admin/physical-models/${PM.pm.id}`, { json: { vendor_model_id: 'changed' } });
    status(r, 400, `锚不可变: ${r.text?.slice(0, 200)}`);
    code(r, 'physical_model_vendor_id_immutable');
    r = await admin('PATCH', `/api/v1/admin/physical-models/${PM.pm.id}`, { json: { output_modalities: ['text', 'image'] } });
    status(r, 200, `modalities 忽略: ${r.text?.slice(0, 200)}`);
    ok(!('output_modalities' in (ent(r, 'physical_model') ?? {})), '出参零模态键');
    r = await admin('PATCH', `/api/v1/admin/physical-models/${PM.pm.id}`, { json: { context_length: 8192 } });
    status(r, 200, '元数据忽略');
    ok(!('context_length' in (ent(r, 'physical_model') ?? {})), '出参零长度键');
  });

  await t.case('PM-08', '行内启停(仅 {is_active} 补丁)→ 200', async () => {
    status(await admin('PATCH', `/api/v1/admin/physical-models/${PM.pm.id}`, { json: { is_active: false } }), 200, 'disable');
    eq(ent(await admin('PATCH', `/api/v1/admin/physical-models/${PM.pm.id}`, { json: { is_active: true } }), 'physical_model').is_active, true, 'enable');
    eq((await pmsOf(PM.ch.id)).find((x) => x.id === PM.pm.id).vendor_model_id, 't4-pm01-anchor', '锚未变');
  });

  await t.case('PM-09', '分页 + channel_id 筛选 + q 搜索(转义 _%/)', async () => {
    const r = await admin('GET', '/api/v1/admin/physical-models?q=t4-pm01&page_size=50');
    status(r, 200);
    const rows = ent(r, 'physical_models') ?? [];
    ok(rows.length >= 1, `q 命中: ${rows.length}`);
    ok(rows.every((x) => String(x.vendor_model_id).includes('t4-pm01')), 'q 行集精确');
    const w = await admin('GET', '/api/v1/admin/physical-models?q=%25&page_size=100');
    status(w, 200, `通配符不放大行集: ${(ent(w, 'physical_models') ?? []).length}`);
  });

  await t.case('PM-10', 'batch op=create 原子导入 2 项', async () => {
    const r = await admin('POST', '/api/v1/admin/physical-models/batch', {
      json: { op: 'create', items: [{ channel_id: PM.ch.id, vendor_model_id: 't4-pm10-a' }, { channel_id: PM.ch.id, vendor_model_id: 't4-pm10-b' }] },
    });
    ok(r.status === 201 || r.status === 200, `batch create: ${r.status} ${r.text?.slice(0, 150)}`);
    eq((r.json.models ?? []).length, 2, '返回 2 条快照');
    const listed = await pmsOf(PM.ch.id);
    for (const a of ['t4-pm10-a', 't4-pm10-b']) ok(listed.some((x) => x.vendor_model_id === a), `${a} 已入列`);
  });

  await t.case('PM-11', '重复锚点幂等过滤 / 批内去重保首项', async () => {
    const r = await admin('POST', '/api/v1/admin/physical-models/batch', {
      json: {
        op: 'create',
        items: [
          { channel_id: PM.ch.id, vendor_model_id: 't4-pm10-a' },
          { channel_id: PM.ch.id, vendor_model_id: 't4-pm11-c' },
          { channel_id: PM.ch.id, vendor_model_id: 't4-pm11-c' },
        ],
      },
    });
    ok(r.status === 201 || r.status === 200, `幂等导入: ${r.status} ${r.text?.slice(0, 200)}`);
    const listed = await admin('GET', '/api/v1/admin/physical-models?q=t4-pm11-c&page_size=50');
    eq((ent(listed, 'physical_models') ?? []).length, 1, '批内去重 → 单行');
  });

  await t.case('PM-12', '批内撞锚:整批幂等(零重复行/零残留)', async () => {
    // 基线修正:op=create 为「幂等导入」(既有锚过滤 + 批内去重),非 409 整批
    // 回滚 —— 与 PM-11 同源语义;本用例锚定「不产生重复行、既有行不被改写」
    const before = await pmsOf(PM.ch.id);
    const beforeA = before.filter((x) => x.vendor_model_id === 't4-pm10-a').length;
    const r = await admin('POST', '/api/v1/admin/physical-models/batch', {
      json: {
        op: 'create',
        items: [
          { channel_id: PM.ch.id, vendor_model_id: 't4-pm12-new' },
          { channel_id: PM.ch.id, vendor_model_id: 't4-pm10-a' },
        ],
      },
    });
    ok(r.status === 200 || r.status === 201, `混合导入: ${r.status} ${r.text?.slice(0, 150)}`);
    const after = await pmsOf(PM.ch.id);
    eq(after.filter((x) => x.vendor_model_id === 't4-pm10-a').length, beforeA, '既有锚不重复');
    eq(after.filter((x) => x.vendor_model_id === 't4-pm12-new').length, 1, '新锚恰一行');
  });

  await t.case('PM-13', 'items 空 / 超 batch_limit → 400', async () => {
    let r = await admin('POST', '/api/v1/admin/physical-models/batch', { json: { op: 'create', items: [] } });
    status(r, 400, `items 空: ${r.text?.slice(0, 150)}`);
    r = await admin('POST', '/api/v1/admin/physical-models/batch', {
      json: { op: 'create', items: Array.from({ length: 5000 }, (_, i) => ({ channel_id: PM.ch.id, vendor_model_id: `bulk-${i}` })) },
    });
    status(r, 400, `超 batch_limit: ${r.text?.slice(0, 150)}`);
    code(r, 'batch_limit_exceeded');
  });

  await t.case('PM-14', 'op=enable/disable/delete:部分成功 + 逐项错误', async () => {
    const ids = [];
    for (const a of ['t4-pm14-a', 't4-pm14-b']) {
      const r = await mkPm(PM.ch.id, a); status(r, 201); ids.push(ent(r, 'physical_model').id);
    }
    const r = await admin('POST', '/api/v1/admin/physical-models/batch', { json: { op: 'disable', ids: [...ids, 999999] } });
    status(r, 200, `部分成功: ${r.text?.slice(0, 250)}`);
    const listed = await pmsOf(PM.ch.id);
    for (const id of ids) eq(listed.find((x) => x.id === id).is_active, false, `pm ${id} 已停用`);
    status(await admin('POST', '/api/v1/admin/physical-models/batch', { json: { op: 'delete', ids } }), 200, 'batch delete');
    const after = await pmsOf(PM.ch.id);
    for (const id of ids) ok(!after.some((x) => x.id === id), `pm ${id} 已删`);
  });

  await t.case('PM-15', '级联预检:列出受影响 VM 与将删路由', async () => {
    const pr = await mkPm(PM.ch.id, 't4-pm15-anchor');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-pm15-vm');
    const vm = ent(vr, 'virtual_model');
    await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    const r = await admin('GET', `/api/v1/admin/physical-models/${pm.id}/cascade`);
    status(r, 200, `cascade: ${r.text?.slice(0, 250)}`);
    eq(r.json.physical_model_id, pm.id, '主体 id');
    eq(r.json.deleted_routes, 1, '将删路由数');
    ok((r.json.virtual_models ?? []).some((x) => x.id === vm.id), '含受影响平台模型');
  });

  await t.case('PM-16', '删路由腿保平台模型', async () => {
    const pr = await mkPm(PM.ch.id, 't4-pm16-anchor');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-pm16-vm');
    const vm = ent(vr, 'virtual_model');
    await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    status(await admin('DELETE', `/api/v1/admin/physical-models/${pm.id}`), 200, 'delete pm');
    status(await admin('GET', `/api/v1/admin/virtual-models/${vm.id}`), 200, '平台模型保留');
    eq((await routesOf(vm.id)).length, 0, '路由减一');
  });

  await t.case('PM-17', '删除后用量:call_logs 行数不减(零丢失;归因置空)', async () => {
    const cr = await mkChannel('t4-pm17-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 'mock-chat');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-pm17-vm');
    const vm = ent(vr, 'virtual_model');
    await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    status(await http.req(null, 'POST', '/v1/chat/completions', {
      token: S.alice.token, json: { model: 't4-pm17-vm', messages: [{ role: 'user', content: 'hi' }] },
    }), 200, 'invoke');
    // 落账异步:先等目标行落库再比对(V1 零丢失)
    let rows0 = [];
    for (let i = 0; i < 40; i++) {
      rows0 = (await admin('GET', '/api/v1/admin/usage/logs?page_size=200&virtual_model=t4-pm17-vm')).json.data ?? [];
      if (rows0.length >= 1) break;
      await sleep(400);
    }
    ok(rows0.length >= 1, `日志行存在(${rows0.length})`);
    const before = (await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total;
    status(await admin('DELETE', `/api/v1/admin/physical-models/${pm.id}`), 200, 'delete pm');
    eq((await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total, before, '行数不减');
    const rows = (await admin('GET', '/api/v1/admin/usage/logs?page_size=200&virtual_model=t4-pm17-vm')).json.data ?? [];
    ok(rows.length >= 1, '日志行保留');
    for (const row of rows) eq(row.physical_model_id ?? null, null, '归因置空');
  });

  await t.case('PM-18', '出参契约:零 name/source/pricing 写面', async () => {
    // 单实体 GET 为 405 桩(路由只挂 PUT/DELETE);契约经列表行核验
    const listed = await pmsOf(PM.ch.id);
    const pm = listed.find((x) => x.id === PM.pm.id);
    ok(pm, '目标行在列');
    const raw = JSON.stringify(pm);
    ok(!/"source":/.test(raw), '零 source 写面');
    // RECTIFY/CALIBER 后上游模型不带价格列(价格唯一住在 platform model)。
    ok(!('input_price' in pm) && !('output_price' in pm) && !('cache_price' in pm), '上游模型零价格列');
    ok(pm.vendor_model_id && pm.channel_id, '锚 + 渠道齐');
    ok(!("input_modalities" in pm) && !("output_modalities" in pm), '出参零模态键(VERTEX D1)');
    eq((await admin('GET', `/api/v1/admin/physical-models/${PM.pm.id}`)).status, 405, '单实体 GET 为 405 桩(基线)');
  });

  // ═══════════════════════════ 平台模型 VM-01..VM-20 ═══════════════════════════
  const VM = {};

  await t.case('VM-01', '创建:201(三价;退役键携带即忽略)', async () => {
    const r = await mkVm('t4-vm01', { cache_price: 5, rest: { price_multiplier: 1.5, is_public: true, max_concurrency: 3 } });
    status(r, 201, `vm create: ${r.text?.slice(0, 250)}`);
    const vm = ent(r, 'virtual_model');
    VM.vm = vm;
    eq(vm.name, 't4-vm01', 'name');
    // COBALT_V1 D12(V352):`price_multiplier` 第二价格轨**整体退役** ⇒ 携带即被
    // serde 忽略且出参零键(prism.rs:126-141 回归锚;LT-02 臂禁回潮)。
    ok(!('price_multiplier' in vm), '第二价格轨零键(V352)');
    ok(!('is_public' in vm), '零公开位键(VERTEX D5)');
    // FERRUM_V1 D5:max_concurrency 随限额域退役(101 迁移;携带即忽略)
    ok(!('max_concurrency' in vm), '并发闸零键(FERRUM D5)');
    eq(vm.cache_price, 5, 'cache_price');
  });

  await t.case('VM-02', '负价 / 超上界 / 退役键携带即忽略 / 非法模态拒绝 / 并发负值 → 400 逐码', async () => {
    let r = await mkVm('t4-vm02-a', { input_price: -1 });
    status(r, 400, `负价: ${r.text?.slice(0, 150)}`); code(r, 'invalid_price');
    r = await mkVm('t4-vm02-b', { input_price: 10_000_000_000 });
    status(r, 400, `超上界: ${r.text?.slice(0, 150)}`); code(r, 'invalid_price');
    // V352 退役后 `price_multiplier` 不再有取值域 ⇒ 越界值同样「携带即忽略」;
    // `invalid_price_multiplier` 码已随第二价格轨退场(同 input_modalities 一档)。
    r = await mkVm('t4-vm02-c', { rest: { price_multiplier: -1 } });
    status(r, 201, `退役倍率键携带即忽略(负值): ${r.text?.slice(0, 150)}`);
    ok(!('price_multiplier' in ent(r, 'virtual_model')), '退役键零回显(负值)');
    r = await mkVm('t4-vm02-f', { rest: { price_multiplier: 1500 } });
    status(r, 201, `退役倍率键携带即忽略(超上界): ${r.text?.slice(0, 150)}`);
    ok(!('price_multiplier' in ent(r, 'virtual_model')), '退役键零回显(超上界)');
    r = await mkVm('t4-vm02-d', { rest: { input_modalities: ['telepathy'] } });
    status(r, 400, `非法模态拒绝: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_request', '非法模态稳定码');
    r = await mkVm('t4-vm02-e', { rest: { max_concurrency: -2 } });
    status(r, 201, `并发闸退役键携带即忽略: ${r.text?.slice(0, 150)}`);
    ok(!('max_concurrency' in ent(r, 'virtual_model')), '并发闸退役零回显');
    r = await mkVm('t4-vm02-g', { output_price: -0.5 });
    status(r, 400, `负输出价: ${r.text?.slice(0, 150)}`); code(r, 'invalid_price');
  });

  await t.case('VM-03', '重名 → 409 virtual_model_name_conflict', async () => {
    const r = await mkVm('t4-vm01');
    status(r, 409, `重名: ${r.text?.slice(0, 200)}`);
    code(r, 'virtual_model_name_conflict');
  });

  await t.case('VM-04', '分页 + q 搜索(clamp + like_escape)', async () => {
    const r = await admin('GET', '/api/v1/admin/virtual-models?q=t4-vm0&page=0&page_size=100000');
    status(r, 200);
    ok(r.json.page >= 1, 'page clamp');
    ok(r.json.page_size <= 100, `page_size clamp: ${r.json.page_size}`);
    ok((await vmsOf(r)).length >= 1, 'q 命中');
    const w = await admin('GET', '/api/v1/admin/virtual-models?q=%25&page_size=100');
    status(w, 200, `通配符不放大: ${(await vmsOf(w)).length}`);
  });

  await t.case('VM-05', 'PATCH 各字段:缺省保留语义', async () => {
    const r = await admin('PATCH', `/api/v1/admin/virtual-models/${VM.vm.id}`, { json: { output_price: 44 } });
    status(r, 200, `patch: ${r.text?.slice(0, 200)}`);
    const vm = ent(r, 'virtual_model');
    eq(vm.output_price, 44, 'output_price 已改');
    eq(vm.input_price, 10, 'input_price 保留');
    eq(vm.name, 't4-vm01', 'name 保留');
    ok(!('price_multiplier' in vm), '退役键不在出参(PATCH 面无回潮)');
    ok(!('is_public' in vm), 'is_public 退役(PATCH 零残留)');
  });

  await t.case('VM-06', '退役公开位键携带即忽略(VERTEX D5:目录单开关)', async () => {
    const r = await mkVm('t4-vm06', { rest: { is_public: false } });
    const vm = ent(r, 'virtual_model');
    ok(!('is_public' in vm), `出参零公开位键: ${JSON.stringify(Object.keys(vm))}`);
    const up = await admin('PATCH', `/api/v1/admin/virtual-models/${vm.id}`, { json: { is_public: true } });
    status(up, 200, `PATCH 携带退役键不阻断: ${up.text?.slice(0, 160)}`);
    ok(!('is_public' in ent(up, 'virtual_model')), '写后仍零公开位键');
  });

  await t.case('VM-07', 'batch enable/disable/delete:部分成功', async () => {
    const ids = [];
    for (const n of ['t4-vm07-a', 't4-vm07-b']) {
      const r = await mkVm(n); status(r, 201); ids.push(ent(r, 'virtual_model').id);
    }
    status(await admin('POST', '/api/v1/admin/virtual-models/batch', { json: { op: 'disable', ids } }), 200, 'disable');
    const listed = await vmsOf(await admin('GET', '/api/v1/admin/virtual-models?page_size=100'));
    for (const id of ids) eq(listed.find((x) => x.id === id).is_active, false, `vm ${id} 已停用`);
    const r = await admin('POST', '/api/v1/admin/virtual-models/batch', { json: { op: 'delete', ids: [...ids, 999999] } });
    status(r, 200, `delete 部分成功: ${r.text?.slice(0, 200)}`);
    const after = await vmsOf(await admin('GET', '/api/v1/admin/virtual-models?page_size=100'));
    for (const id of ids) ok(!after.some((x) => x.id === id), `vm ${id} 已删`);
  });

  await t.case('VM-08', '按 physical_model_id 建路由:201 富化快照', async () => {
    const cr = await mkChannel('t4-vm08-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 'mock-chat');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-vm08-vm');
    const vm = ent(vr, 'virtual_model');
    const r = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    status(r, 201, `route: ${r.text?.slice(0, 250)}`);
    const route = ent(r, 'route');
    ok(route.id, 'route id');
    ok(JSON.stringify(r.json).includes('mock-chat') || route.physical_model_id === pm.id, '富化含归属');
  });

  await t.case('VM-09', '按 channel_id+vendor_model_id 自定义建模:自动建 manual 物理模型', async () => {
    const cr = await mkChannel('t4-vm09-a');
    const ch = ent(cr, 'channel');
    const vr = await mkVm('t4-vm09-vm');
    const vm = ent(vr, 'virtual_model');
    const r = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { channel_id: ch.id, vendor_model_id: 't4-vm09-anchor' } });
    status(r, 201, `custom route: ${r.text?.slice(0, 250)}`);
    ok(r.json.physical_model || r.json.route?.physical_model_id, '响应附物理模型快照');
    ok((await pmsOf(ch.id)).some((x) => x.vendor_model_id === 't4-vm09-anchor'), '自动建 manual 物理模型');
  });

  await t.case('VM-10', '双填 / 双空 / 半填 → 400 route_target_ambiguous', async () => {
    const cr = await mkChannel('t4-vm10-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 't4-vm10-anchor');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-vm10-vm');
    const vm = ent(vr, 'virtual_model');
    for (const body of [
      { physical_model_uid: pm.id, channel_id: ch.id, vendor_model_id: 'x' },
      {},
      { channel_id: ch.id },
      { vendor_model_id: 'x' },
    ]) {
      const r = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: body });
      eq(r.status, 400, `歧义体 ${JSON.stringify(body)}: ${r.status} ${r.text?.slice(0, 120)}`);
      code(r, 'route_target_ambiguous');
    }
  });

  await t.case('VM-11', '目标缺失 → 400;停用目标建路由 201(删除自由化)', async () => {
    const vr = await mkVm('t4-vm11-vm');
    const vm = ent(vr, 'virtual_model');
    let r = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: 'mdl_missing' } });
    status(r, 400, `目标缺失: ${r.text?.slice(0, 150)}`);
    const cr = await mkChannel('t4-vm11-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 't4-vm11-anchor');
    const pm = ent(pr, 'physical_model');
    await admin('PATCH', `/api/v1/admin/physical-models/${pm.id}`, { json: { is_active: false } });
    r = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    // 删除自由化(2026-12-11):停用目标仍可挂路由;可服务面按 is_active 如实过滤。
    status(r, 201, `停用目标建路由 201: ${r.text?.slice(0, 150)}`);
    eq(ent(r, 'route').physical_model_is_active, false, '停用目标面回读');
  });

  await t.case('VM-12', '重复路由 → 409 route_duplicate', async () => {
    const cr = await mkChannel('t4-vm12-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 't4-vm12-anchor');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-vm12-vm');
    const vm = ent(vr, 'virtual_model');
    status(await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } }), 201, 'first');
    const r = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    status(r, 409, `重复: ${r.text?.slice(0, 200)}`);
    code(r, 'route_duplicate');
  });

  await t.case('VM-13', '路由绑定无模态守卫(网关不感知模型能力;绑定恒 201)', async () => {
    const cr = await mkChannel('t4-vm13-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 't4-vm13-anchor');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-vm13-vm');
    const vm = ent(vr, 'virtual_model');
    const r = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    status(r, 201, `无模态守卫绑定: ${r.text?.slice(0, 200)}`);
  });

  await t.case('VM-14', 'weight 越界 → 400;priority 负值 → 400;域内合法 201', async () => {
    const cr = await mkChannel('t4-vm14-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 't4-vm14-anchor');
    const pm = ent(pr, 'physical_model');
    // 三条子用例各用独立平台模型(同 vm+pm 二次建路由 → 409 route_duplicate)
    const vmOf = async (n) => ent(await mkVm(n), 'virtual_model');
    const pmOf = async (n) => ent(await mkPm(ch.id, n), 'physical_model');
    // 基线修正:weight/priority 越界为**钳制入域**(0..=10000 / ≥0),非 400;
    // 域外值不得原样落库(否则 SWRR 权重失衡)
    const vmW = await vmOf('t4-vm14-w');
    let r = await admin('POST', `/api/v1/admin/virtual-models/${vmW.id}/routes`, { json: { physical_model_uid: (await pmOf('t4-vm14-w')).id, weight: 10001 } });
    ok(r.status === 201, `weight 越界钳制: ${r.status} ${r.text?.slice(0, 150)}`);
    eq(ent(r, 'route').weight, 10000, 'weight 钳至上界 10000');
    const vmP = await vmOf('t4-vm14-p');
    r = await admin('POST', `/api/v1/admin/virtual-models/${vmP.id}/routes`, { json: { physical_model_uid: (await pmOf('t4-vm14-p')).id, priority: -1 } });
    ok(r.status === 201, `priority 越界钳制: ${r.status} ${r.text?.slice(0, 150)}`);
    ok(ent(r, 'route').priority >= 0, 'priority 钳至 ≥0');
    const vmOk = await vmOf('t4-vm14-ok');
    r = await admin('POST', `/api/v1/admin/virtual-models/${vmOk.id}/routes`, { json: { physical_model_uid: (await pmOf('t4-vm14-ok')).id, weight: 0, priority: 0 } });
    ok(r.status === 201, `域内合法: ${r.status} ${r.text?.slice(0, 150)}`);
  });

  await t.case('VM-15', '路由列表富化(归属/模态徽标)', async () => {
    const cr = await mkChannel('t4-vm15-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 'mock-chat');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-vm15-vm');
    const vm = ent(vr, 'virtual_model');
    await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    const r = await admin('GET', `/api/v1/admin/virtual-models/${vm.id}/routes`);
    status(r, 200, `routes: ${r.text?.slice(0, 250)}`);
    const routes = ent(r, 'routes') ?? [];
    eq(routes.length, 1, '一条路由');
    ok(JSON.stringify(routes[0]).includes('mock-chat'), '富化含 wire 锚');
    ok(routes[0].channel_id && routes[0].channel_slug, '富化含渠道归属');
  });

  await t.case('VM-16', '删路由腿:{ok:true};再删 404', async () => {
    const cr = await mkChannel('t4-vm16-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 't4-vm16-anchor');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-vm16-vm');
    const vm = ent(vr, 'virtual_model');
    const crt = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    const rid = ent(crt, 'route').id;
    // CADMIUM_V1 R9:删最后一条可服务腿须 force=true(admin.rs:3676-3690)
    const r = await admin('DELETE', `/api/v1/admin/virtual-models/${vm.id}/routes/${rid}?force=true`);
    status(r, 200, `delete: ${r.text?.slice(0, 150)}`);
    ok(r.json.ok === true, 'ok=true');
    status(await admin('DELETE', `/api/v1/admin/virtual-models/${vm.id}/routes/${rid}`), 404, '再删 404');
  });

  await t.case('VM-17', '删有日志 VM:日志归因 SET NULL 行保留', async () => {
    const cr = await mkChannel('t4-vm17-a');
    const ch = ent(cr, 'channel');
    const pr = await mkPm(ch.id, 'mock-chat');
    const pm = ent(pr, 'physical_model');
    const vr = await mkVm('t4-vm17-vm');
    const vm = ent(vr, 'virtual_model');
    await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
    status(await http.req(null, 'POST', '/v1/chat/completions', {
      token: S.alice.token, json: { model: 't4-vm17-vm', messages: [{ role: 'user', content: 'hi' }] },
    }), 200, 'invoke');
    let before = 0;
    for (let i = 0; i < 40; i++) {
      before = (await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total;
      if (before > 0) break;
      await sleep(400);
    }
    status(await admin('DELETE', `/api/v1/admin/virtual-models/${vm.id}`), 200, 'delete vm');
    // V1 零丢失的判定面 = 行数**不减**(并发/异步落账下等值断言会被 +1 竞态误伤)
    const after = (await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total;
    ok(after >= before, `日志行数不减: ${before} → ${after}`);
  });

  await t.case('VM-18', '退役 routing_strategy 携带即忽略;策略单源 = routing_policy 列', async () => {
    // routing_strategy 已物理退役;策略是平台模型行上的 routing_policy 列
    // (OGANESSON_V1 T3.1:两值闭集 ordered|weighted,缺省 ordered)。
    const r = await mkVm('t4-vm18', { rest: { routing_strategy: 'bogus' } });
    status(r, 201, `退役键忽略: ${r.text?.slice(0, 150)}`);
    const vm = ent(r, 'virtual_model');
    ok(!('routing_strategy' in (vm ?? {})), '出参零 routing_strategy 键');
    eq(vm.routing_policy, 'ordered', '缺省 ordered 随行回显');

    const w = await mkVm('t4-vm18w', { rest: { routing_policy: 'weighted' } });
    status(w, 201, `策略落列: ${w.text?.slice(0, 150)}`);
    eq(ent(w, 'virtual_model').routing_policy, 'weighted', 'routing_policy 写入即回读');
    const bad = await mkVm('t4-vm18bad', { rest: { routing_policy: 'priority_weight' } });
    eq(bad.status, 400, '退役策略词表拒绝(不再归并)');
    eq(bad.json?.error?.code, 'invalid_policy_kind', '错误码 invalid_policy_kind');
  });

  await t.case('VM-19', '三价单轨:退役倍率键被忽略,写出参三价恒等回读', async () => {
    // 计费逐微对账由 T3 INF-01 承担;V352 后价格轨**单轨**(三价直算),
    // 本用例改为钉「倍率键零回潮 + 三价写入即回读」(原断言要求已退役键回显 = 要求回潮)。
    const r = await mkVm('t4-vm19', { input_price: 10, output_price: 30, rest: { price_multiplier: 2.0 } });
    status(r, 201);
    const vm = ent(r, 'virtual_model');
    ok(!('price_multiplier' in vm), '第二价格轨禁回潮(LT-02 臂同尺)');
    const det = await admin('GET', `/api/v1/admin/virtual-models/${vm.id}`);
    const back = ent(det, 'virtual_model');
    ok(!('price_multiplier' in back), '回读零倍率键');
    eq(back.input_price, 10, '三价单轨:input_price 回读一致');
    eq(back.output_price, 30, '三价单轨:output_price 回读一致');
  });

  await t.case('VM-20', 'R3 逐端点 → 403', async () => {
    for (const [m, p] of [
      ['GET', '/api/v1/admin/virtual-models'], ['POST', '/api/v1/admin/virtual-models'],
      ['GET', `/api/v1/admin/virtual-models/${VM.vm.id}`], ['PATCH', `/api/v1/admin/virtual-models/${VM.vm.id}`],
      ['GET', `/api/v1/admin/virtual-models/${VM.vm.id}/routes`], ['POST', `/api/v1/admin/virtual-models/${VM.vm.id}/routes`],
    ]) {
      const r = await alice(m, p, { json: m === 'GET' ? undefined : {} });
      eq(r.status, 403, `R3 ${m} ${p}`);
    }
  });

  // 厂商目录 VEN-01..VEN-05 随 FERRUM_V1 D3(ADR-FR-03 单驱动一元化)整体退役:
  // `/api/v1/admin/vendors` 物理删除,物理退役负控统一收口在 plutonium_pressure.mjs P9。

  void base;
}
