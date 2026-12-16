//! T3 — 推理链路(INF-01..INF-26)。
//! 纪律:
//! * 用例编号与任务文档逐条对齐;预期取自文档 §3「推理判定序」;
//! * FERRUM_V1:计划三轴/额度窗/限流域物理退役 —— 原限流三连(INF-20..23)删除,
//!   推理前置只剩钱包足额;
//! * mock 行为一律走**路径前缀开关**(网关 base_url 只拼路径、不透传 query)。
import { ok, eq, approx, status, code, sleep } from '../lib/util.mjs';

export const meta = { id: 'T3', title: '推理链路' };

const ALLP = ['openai-completions', 'openai-responses', 'anthropic-messages'];

export async function run(ctx) {
  const { http, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  try {
    await cases(ctx);
  } finally {
    await admin('PATCH', '/api/v1/admin/settings', {
      json: {
        stream_idle_timeout_secs: S.settingsBaseline.stream_idle_timeout_secs ?? 120,
        protocol_conversion_enabled: false,
        error_messages: { model_not_found: '' },
      },
    });
  }
}

async function cases(ctx) {
  const { http, base, mockBase, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  const alice = (token, m, p, o = {}) => http.req(null, m, p, { ...o, token });
  const chat = (token, model, extra = {}, opts = {}) => http.req(null, 'POST', '/v1/chat/completions', {
    token, json: { model, messages: [{ role: 'user', content: 'hi' }], ...extra }, ...opts,
  });
  const A = S.alice.token;
  const ent = (res, key) => (res.json && res.json[key] !== undefined ? res.json[key] : res.json);

  const total = async (token) => (await http.req(null, 'GET', '/api/v1/usage/logs?page_size=1', { token })).json.total ?? 0;
  const logs = async (token) => (await http.req(null, 'GET', '/api/v1/usage/logs?page_size=200', { token })).json.data ?? [];
  /** 轮询等待某模型的最新落账行(落账异步,避免 sleep 竞态)。 */
  const rowAfter = async (token, model, prevTotal) => {
    const dl = Date.now() + 20000;
    while (Date.now() < dl) {
      const r = await http.req(null, 'GET', '/api/v1/usage/logs?page_size=200', { token });
      if ((r.json?.total ?? 0) > prevTotal) {
        const hit = (r.json.data ?? []).find((d) => d.virtual_model_name === model);
        if (hit) return hit;
      }
      await sleep(400);
    }
    throw new Error(`row for ${model} not settled`);
  };
  /** 等待某模型出现任意落账行(不依赖行数增量的场景,如 images)。 */
  const waitRow = async (token, model, pred = () => true) => {
    const dl = Date.now() + 20000;
    while (Date.now() < dl) {
      const hit = (await logs(token)).find((d) => d.virtual_model_name === model && pred(d));
      if (hit) return hit;
      await sleep(400);
    }
    throw new Error(`row for ${model} not settled`);
  };
  /** 等待某模型出现非 success 行(失败落账)。 */
  const errRow = async (token, model, re) => {
    // 失败/断连行只出现在管理端全维明细;用户面明细只回成功调用(GA-02 口径)。
    const dl = Date.now() + 25000;
    while (Date.now() < dl) {
      const rows = (await admin('GET', `/api/v1/admin/usage/logs?page_size=200&status=error&virtual_model=${encodeURIComponent(model)}`)).json.data ?? [];
      const row = rows.find((d) => d.virtual_model_name === model && d.status !== 'success');
      if (row && (!re || re.test(`${row.error_message ?? ''} ${row.error_code ?? ''}`))) return row;
      await sleep(400);
    }
    throw new Error(`ERROR row for ${model} not settled`);
  };

  /** 一站式建链:平台实例(执行腿)→ 上游模型(锚)→ 平台模型 → 路由。
   *  RADON_V1 D3:实例 = 唯一创建入口;夹具经管理端子资源写凭据(不触发
   *  上游校验),保持既有断言形状。 */
  const chain = async (name, opts = {}) => {
    // RADON D7 时序:先以可通过目录校验的 mockBase 建实例并提交凭证,再切目标腿;
    // 否则 /mode-http5 等恒失败腿会在凭证校验阶段先撞 422。
    const target = mockBase + (opts.path ?? '');
    const ir = await admin('POST', '/api/v1/admin/provider-instances', {
      json: {
        display_name: 't3-' + name,
        driver_name: 'custom',
        protocols: opts.protocols ?? ALLP,
        base_url: mockBase,
      },
    });
    status(ir, 201, `instance ${name}: ${ir.text?.slice(0, 150)}`);
    const pi = ir.json.provider_instance;
    // LAWRENCIUM_V1 D1:实例 DTO 已无 channel_id(执行腿 = 内部实现)⇒ 模型走实例面。
    if (!opts.noCredential) {
      const kr = await admin('POST', `/api/v1/provider-instances/${pi.id}/credentials`, {
        json: { api_key: 'k-' + name, label: 't3' },
      });
      status(kr, 201, `credential ${name}`);
    }
    if (target !== mockBase) {
      status(await admin('PATCH', `/api/v1/admin/provider-instances/${pi.id}`, {
        json: { endpoints: [{ base_url: target, protocols: opts.protocols ?? ALLP, priority: 100 }] },
      }), 200, `endpoints ${name}`);
    }
    const pr = await admin('POST', `/api/v1/admin/provider-instances/${pi.id}/models`, {
      json: { vendor_model_id: opts.anchor ?? 'mock-chat' },
    });
    status(pr, 201, `pm ${name}`);
    const pm = pr.json.instance_model ?? pr.json.physical_model ?? pr.json;
    const vr = await admin('POST', '/api/v1/admin/virtual-models', {
      json: {
        name: 'vm-t3-' + name,
        input_price: opts.prices?.[0] ?? 10, output_price: opts.prices?.[1] ?? 30, cache_price: opts.prices?.[2] ?? 0,
        // VERTEX_V1 D1:模态入参随能力感知退役(携带即忽略)
        ...(opts.vmExtra ?? {}),
      },
    });
    status(vr, 201, `vm ${name}: ${vr.text?.slice(0, 150)}`);
    const vm = vr.json.virtual_model ?? vr.json;
    if (opts.noRoute !== true) {
      const rr = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
      status(rr, 201, `route ${name}`);
    }
    return { instanceId: pi.id, pm, vm };
  };

  // ───────────────────────── 计费与落账 ─────────────────────────
  await t.case('INF-01', '非流式 + 缓存拆分计费逐微对账(vm-cache)', async () => {
    const n0 = await total(A);
    const r = await chat(A, 'vm-cache');
    status(r, 200, `chat: ${r.text?.slice(0, 150)}`);
    eq(r.json.model, 'vm-cache', '对外虚拟名');
    const row = await rowAfter(A, 'vm-cache', n0);
    approx(row.quote, 0.0054, 1e-9, `cost ${row.quote}`);
    ok(Math.abs(row.quote * 1e6 - 5400) <= 1, '逐微 ≤1 micro');
    eq(row.cached_tokens, 100, 'cached_tokens');
    eq(row.status, 'success', 'success 行');
  });

  await t.case('INF-02', '三价全 0(免费模型)cost=0 且仍落账', async () => {
    const n0 = await total(A);
    status(await chat(A, S.vmFree.name), 200);
    const row = await rowAfter(A, S.vmFree.name, n0);
    eq(row.quote, 0, 'cost 0');
    eq(row.total_tokens, 150, 'tokens counted');
  });

  // ───────────────────────── 流式语义 ─────────────────────────
  const stream = (model, extra = {}, signal) => fetch(base + '/v1/chat/completions', {
    method: 'POST',
    headers: { 'content-type': 'application/json', authorization: `Bearer ${A}` },
    body: JSON.stringify({ model, messages: [{ role: 'user', content: 'hi' }], stream: true, ...extra }),
    signal,
  });

  const { vm: vmStream } = await chain('str', { path: '/mode-stream', anchor: 'mock-chat' });

  await t.case('INF-03', '流式:客户端未请求 include_usage → usage 终帧抑制', async () => {
    const r = await stream(vmStream.name);
    eq(r.status, 200, 'sse status');
    const text = await r.text();
    ok(text.includes('"role":"assistant"'), 'role 首帧');
    ok(!text.includes('"usage"'), 'usage 终帧被抑制');
    ok(text.includes('data: [DONE]'), '[DONE]');
  });

  await t.case('INF-04', '流式:请求 include_usage → usage 终帧回传 + 落账', async () => {
    const n0 = await total(A);
    const r = await stream(vmStream.name, { stream_options: { include_usage: true } });
    const text = await r.text();
    ok(text.includes('"usage"'), 'usage 终帧回传');
    ok(text.includes('data: [DONE]'), '[DONE]');
    const row = await rowAfter(A, vmStream.name, n0);
    approx(row.quote, 0.0021, 1e-9, '流式落账 cost');
  });

  await t.case('INF-05', '客户端中断流 → Drop 兜底落 ERROR 行', async () => {
    // 帧数收短(2 prompt + 4 completion):断连落账在上游流收尾前后即可观测,
    // 不必等 45s 长流把 gateway 读循环拖到 25s 窗口之外。
    const { vm } = await chain('slow', { path: '/p2-c4/mode-stream/slow-300', anchor: 'mock-slow' });
    const ac = new AbortController();
    const p = stream(vm.name, {}, ac.signal)
      .then((r) => r.text()).then((tx) => ({ kind: 'text', tx }))
      .catch((e) => ({ kind: 'abort', msg: String(e?.name || e) }));
    setTimeout(() => ac.abort(), 700);
    const out = await p;
    ok(out.kind === 'abort' && /AbortError|abort/i.test(out.msg), `client aborted (${out.kind})`);
    const row = await errRow(A, vm.name, /disconnect/i);
    eq(row.status, 'error', 'ERROR 行状态');
  });

  await t.case('INF-06', '上游流静默 > stream_idle_timeout_secs → 截断 + ERROR 行', async () => {
    const put = await admin('PATCH', '/api/v1/admin/settings', { json: { stream_idle_timeout_secs: 10 } });
    status(put, 200, `set idle 10: ${put.text?.slice(0, 120)}`);
    const { vm } = await chain('hang', { path: '/hang', anchor: 'mock-hang' });
    const t0 = Date.now();
    // 上游发头后静默:网关按 stream_idle_timeout_secs 截断并落 ERROR 行;
    // 截断表现为「流提前结束」或「连接被关」(后者 fetch 抛错),两者均为预期。
    const resp = await chat(A, vm.name, { stream: true }).catch((e) => ({ status: 0, text: String(e?.name || e) }));
    const dt = Date.now() - t0;
    ok(dt < 25000, `idle timeout 截断(${dt}ms < 25s)`);
    // RHENIUM_V1 T1.2:非正常收尾必须先发入口方言终帧(chat = [DONE]);静默 EOF 已退役。
    ok((resp.text ?? '').includes('[DONE]'), '截断仍发送入口方言终帧 [DONE]');
    // FERRUM_V1 D12(判据改指):WO-77 D7「首包提交」后,**全程静默**的上游先在
    // prime 阶段(同一 `stream_idle_timeout_secs` 预算)判失败 ⇒ 稳定码 `upstream_parse`
    // (通用文案);「已出首包后停摆」才走流内 `stream_idle_timeout`。两者同为
    // 「按 idle 预算截断 + 落失败行」——按**两种合法分类**断言(不放宽:仍要求
    // 截断、仍要求失败行、且只接受这两类码)。
    // 用户面白名单(GA-02)不含 `error_code` ⇒ 可观察的理由载体只有 error_message:
    // 两条合法分类的文案 = 「stream idle timeout」(流内空闲) / 「The upstream service
    // returned an invalid response」(prime 阶段超时,稳定码 upstream_parse)。
    await errRow(A, vm.name, /idle|upstream/i);
  });

  await t.case('INF-07', 'raw_body 字节保真(model 改写 + include_usage 注入 + 未知键透传)', async () => {
    await fetch(mockBase + '/__reset');
    await chat(A, 'vm-chat', { max_completion_tokens: null, top_k: 5, foo: 'bar', stream: true });
    const last = await (await fetch(mockBase + '/__last')).json();
    ok(last.raw, 'captured upstream body');
    const body = JSON.parse(last.raw);
    eq(body.model, 'mock-chat', 'model 改写为 wire 锚');
    eq(body.foo, 'bar', '未知键透传');
    ok('max_completion_tokens' in body && body.max_completion_tokens === null, '显式 null 保真');
    ok(body.stream_options?.include_usage === true, 'include_usage 注入');
  });

  // ───────────────────────── Responses 方言 ─────────────────────────
  await t.case('INF-08', 'responses 原生:非流式 object=response;流式事件齐 + [DONE] 哨兵', async () => {
    // 非流式与流式分属两条渠道(mock 行为由 base_url 路径前缀决定,无法按请求切换)
    const { vm: vmNs } = await chain('resp', { anchor: 'mock-resp' });
    let r = await alice(A, 'POST', '/v1/responses', { json: { model: vmNs.name, input: 'hi' } });
    status(r, 200, `responses: ${r.text?.slice(0, 150)}`);
    eq(r.json.object, 'response', 'object');
    eq(r.json.model, vmNs.name, '虚拟名');

    const { vm: vmS } = await chain('respstr', { path: '/mode-stream', anchor: 'mock-resp' });
    const n0 = await total(A);
    r = await alice(A, 'POST', '/v1/responses', { json: { model: vmS.name, input: 'hi', stream: true } });
    status(r, 200, `responses stream: ${r.status}`);
    const text = r.text ?? '';
    ok(text.includes('response.created'), 'response.created');
    ok(text.includes('response.completed'), 'response.completed');
    ok(text.includes('data: [DONE]'), '流尾 [DONE] 哨兵');
    await rowAfter(A, vmS.name, n0);
  });

  // ───────────────────────── Anthropic 方言 ─────────────────────────
  await t.case('INF-09', 'messages 原生正例 + 缺 max_tokens → 400', async () => {
    let r = await alice(A, 'POST', '/v1/messages', { json: { model: 'vm-claude', max_tokens: 100, messages: [{ role: 'user', content: 'hi' }] } });
    status(r, 200, `messages: ${r.text?.slice(0, 150)}`);
    eq(r.json.type, 'message', 'type');
    ok(typeof r.json.usage?.input_tokens === 'number', 'input_tokens');
    r = await alice(A, 'POST', '/v1/messages', { json: { model: 'vm-claude', messages: [{ role: 'user', content: 'hi' }] } });
    status(r, 400);
    ok(r.text.includes('max_tokens is required'), 'max_tokens 必填文案');
  });

  await t.case('INF-10', 'messages 错误以 Anthropic 信封包装且 code 保留', async () => {
    let r = await alice('bad.token.here', 'POST', '/v1/messages', { json: { model: 'vm-claude', max_tokens: 10, messages: [] } });
    status(r, 401);
    ok(r.json?.error, '401 有错误对象(提取器层 OpenAI 信封基线)');
    r = await alice(A, 'POST', '/v1/messages', { json: { model: 'nope', max_tokens: 10, messages: [{ role: 'user', content: 'x' }] } });
    status(r, 404);
    eq(r.json.type, 'error', 'Anthropic 信封');
    eq(r.json.error?.code, 'model_not_found', '业务 code 保留');
  });

  // ───────────────────────── Images 方言 ─────────────────────────
  await t.case('INF-11', 'images 正例:data[] 透传 + 落账(无 usage → cost 0)', async () => {
    const r = await alice(A, 'POST', '/v1/images/generations', { json: { model: 'vm-img', prompt: 'a cat' } });
    status(r, 200, `images: ${r.text?.slice(0, 150)}`);
    ok(Array.isArray(r.json.data) && r.json.data.length >= 1, 'data[]');
    const row = await waitRow(A, 'vm-img');
    ok(row, 'images 落账行存在');
    eq(row.quote, 0, '无 usage → cost 0');
  });

  // VERTEX_V1 D1(REQ-10):网关不感知模型能力 —— 无本地模态预判,
  // images 请求直达上游,上游拒绝即错误透传(不再有 images_not_supported)
  await t.case('INF-12', 'images 直达上游(零本地模态门禁;上游错误透传)', async () => {
    const r = await alice(A, 'POST', '/v1/images/generations', { json: { model: 'vm-chat', prompt: 'a cat' } });
    ok(!String(r.json?.error?.code ?? '').includes('images_not_supported'),
      `no local images gate: ${r.status} ${r.text?.slice(0, 150)}`);
  });

  // ───────────────────────── 方言校验负例 ─────────────────────────
  await t.case('INF-13', '负 max_tokens / role 非法 → 400(未知参数为基线放行)', async () => {
    let r = await chat(A, 'vm-chat', { max_tokens: -1 });
    status(r, 400, `负 max_tokens: ${r.text?.slice(0, 150)}`);
    r = await http.req(null, 'POST', '/v1/chat/completions', {
      token: A, json: { model: 'vm-chat', messages: [{ role: 'wizard', content: 'hi' }] },
    });
    status(r, 400, `非法 role: ${r.text?.slice(0, 150)}`);
    // 基线(TRANSPARENT_V1 A1):未知参数不再拒绝 —— 原样透传上游,零损耗
    r = await chat(A, 'vm-chat', { top_k: 5, foo: 'bar' });
    status(r, 200, '未知参数透传基线(见任务文档备注)');
  });

  // ───────────────────────── 订阅授权 ─────────────────────────
  await t.case('INF-14', '无订阅用户 → 402 insufficient_balance(按量档钱包闸)', async () => {
    // 零订阅不再是拒绝条件(TOPAZ D2 目录开放):无订阅 ⇒ ④ 按量档,
    // 首道闸 = 钱包预授权(LUTETIUM_V2 令①);空钱包 ⇒ 402 insufficient_balance,
    // 请求不发上游。type 仍 insufficient_quota(与 402 信封同族)。
    const cr = await admin('POST', '/api/v1/admin/users', { json: { username: 'ns14', password: 'User#12345', email: 'ns14@example.com' } });
    status(cr, 201, `create ns14: ${cr.text?.slice(0, 120)}`);
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'ns14', password: 'User#12345' } });
    const r = await chat(lg.json.access_token, 'vm-chat');
    status(r, 402); code(r, 'insufficient_balance');
    eq(r.json.error.type, 'insufficient_quota', 'type 维度');
  });

  await t.case('INF-16', '未知模型 404 / 新模型可直调 / 停用 vm 503', async () => {
    let r = await chat(A, 'nope');
    status(r, 404); code(r, 'model_not_found');
    eq(r.json.error.param, 'model', 'param=model');
    const { vm } = await chain('fresh');
    // 授权只判「模型存在 + 启停」(invoker.rs:497)⇒ 新模型 = 可直调(零订阅门槛)
    r = await chat(A, vm.name);
    ok(r.status !== 404, `新模型可调用(非 404): got ${r.status} ${r.text?.slice(0, 140)}`);
    const dis = await admin('PATCH', `/api/v1/admin/virtual-models/${vm.id}`, { json: { is_active: false } });
    status(dis, 200, 'deactivate vm');
    r = await chat(A, vm.name);
    // 停用腿的稳定契约 = 503 `model_withdrawn`(存在但停用;与「未知模型 404」两分)
    status(r, 503, `停用 vm: ${r.text?.slice(0, 160)}`);
    code(r, 'model_withdrawn');
  });

  await t.case('INF-17', '无路由 / 全停用 → 503 no_physical_models_routed · model_inactive', async () => {
    let r = await chat(A, 'vm-noroute');
    status(r, 503); code(r, 'no_physical_models_routed');
    // 基线细分:路由在但物理模型停用 = model_inactive;路由腿删尽 = no_physical_models_routed
    const { pm, vm } = await chain('inact', { anchor: 'mock-inact' });
    // CADMIUM_V1 R9:停用最后一条可服务腿须带 force=true 知情放行(admin.rs:3652-3671)
    const put = await admin('PATCH', `/api/v1/admin/physical-models/${pm.id}`, { json: { is_active: false, force: true } });
    status(put, 200, `deactivate pm: ${put.text?.slice(0, 160)}`);
    r = await chat(A, vm.name);
    status(r, 503); code(r, 'model_inactive');
  });

  await t.case('INF-18', '驱动拆卸 → 503 vendor_unavailable', async () => {
    // 拆卸需从 workspace 移除成员后重编,DET 档不可达;装配面由 T4 VEN-04 覆盖,
    // 本条登记为 MANUAL 档并给出原因码(同 T1 MANUAL 纪律)。
    t.skip('INF-18', '驱动拆卸 503 vendor_unavailable', 'MANUAL:需重编译移除 workspace 成员;VEN-04 以模拟装配覆盖');
  });

  await t.case('INF-19', 'custom 渠道零凭据零端点 → 409 credential_not_set', async () => {
    // 契约:零 Key = 匿名通道可用;删尽接入点后零凭据零端点 → 409(非 500/502)。
    // 注:custom 无内置默认基址,不得兜底打公网(fail-closed)。
    const { instanceId, vm } = await chain('bare', { anchor: 'mock-bare', noCredential: true });
    let r = await chat(A, vm.name);
    status(r, 200, `匿名通道可用: ${r.text?.slice(0, 100)}`);
    // 契约:零端点配置在写路径 fail-closed(400),旧接入点原子保留 ⇒ 调用仍可用。
    // 历史上「零凭据+零端点 → 409 credential_not_set」只可能来自旧库/迁移态。
    const clr = await admin('PATCH', `/api/v1/admin/provider-instances/${instanceId}`, { json: { endpoints: [] } });
    status(clr, 400, 'clear endpoints rejected');
    code(clr, 'instance_base_url_required', '写路径稳定码');
    r = await chat(A, vm.name);
    status(r, 200, '旧接入点保留,匿名通道仍可用');
  });

  // FERRUM_V1:计划三轴/额度窗/并发闸/限流整体物理退役 —— 原「限流三连」
  // (INF-20 RPM / INF-21 TPM / INF-22 额度窗 / INF-23 用户并发闸)随域删除;
  // 模型调用零速率/并发限制,钱包足额即放行。

  // ───────────────────────── 容错与路由 ─────────────────────────
  await t.case('INF-24', '接入点 failover(5xx 转移)+ 通用 4xx 不转移(网关自有 503)', async () => {
    let r = await chat(A, 'vm-fo'); // 腿1 = /fail-a 502 → 腿2 = mock 200
    status(r, 200, 'failover to leg-b');
    // VENIA/core 91c4581:通用 400(无客户端可自修细信号)= UpstreamRejected,
    // 由网关按自有类重建 503(上游状态只进管理台账),不再原样透传。
    const { vm } = await chain('r400', { path: '/r400', anchor: 'mock-400' });
    r = await chat(A, vm.name);
    status(r, 503, '通用 4xx 归网关自有状态');
    code(r, 'upstream_error', '上游 4xx 由网关重建为自有码(原文只进管理台账)');
    // 403 = 凭证失效类 ⇒ 进入 failover;单腿耗尽后网关自有 503 upstream_error。
    const { vm: vm403 } = await chain('r403', { path: '/r403', anchor: 'mock-403' });
    r = await chat(A, vm403.name);
    status(r, 503, '403 按凭证失效 failover 耗尽');
    code(r, 'upstream_error', '网关自有码');
  });

  await t.case('INF-25', '全候选 5xx → 透传最后上游错误(转换启用时跨协议候选参与)', async () => {
    const { vm } = await chain('http5', { path: '/mode-http5', anchor: 'mock-5xx' });
    let r = await chat(A, vm.name);
    ok(r.status >= 500, `上游 5xx 透传(${r.status})`);
    ok(/mock 5xx|upstream/i.test(r.text ?? ''), `raw_error 透传: ${r.text?.slice(0, 120)}`);
    // 协议转换开关回归:单协议(anthropic-only)候选在停用态被拒、启用态参与。
    // FERRUM_V1 D12(判据改指):WO-79 D8「转换出厂开」后缺省 = true ⇒ 本判据**显式设态**
    // (不再赌出厂值;off ⇒ 503 / on ⇒ 200 / 復 off ⇒ 503 三步语义不变)。
    await admin('PATCH', '/api/v1/admin/settings', { json: { protocol_conversion_enabled: false } });
    r = await chat(A, 'vm-anthconv');
    status(r, 503); code(r, 'protocol_not_supported_by_model', '停用态拒绝(CADMIUM R3:400→503)');
    await admin('PATCH', '/api/v1/admin/settings', { json: { protocol_conversion_enabled: true } });
    r = await chat(A, 'vm-anthconv');
    status(r, 200, `转换启用放行: ${r.text?.slice(0, 120)}`);
    await admin('PATCH', '/api/v1/admin/settings', { json: { protocol_conversion_enabled: false } });
    r = await chat(A, 'vm-anthconv');
    status(r, 503, '恢复停用');
  });

  await t.case('INF-26', '文案 settings 热改与空串恢复(占位符渲染)', async () => {
    await admin('PATCH', '/api/v1/admin/settings', { json: { error_messages: { model_not_found: 'CUSTOM-MODEL {model} missing' } } });
    let r = await chat(A, 'nope');
    ok(r.json.error.message.includes('CUSTOM-MODEL nope missing'), `文案: ${r.json.error.message}`);
    await admin('PATCH', '/api/v1/admin/settings', { json: { error_messages: { model_not_found: '' } } });
    r = await chat(A, 'nope');
    ok(!r.json.error.message.includes('CUSTOM'), '空串恢复默认');
  });
}
