//! THZ — HORIZON_V1 契约门禁(§6 门禁清单落验收轨;业主八项要求的 API 面事实)。
//!
//! 覆盖类别(与 e2e/vitest 分工:本任务只断言**服务端契约**,呈现层另见 m01/j19/j20 与 spec):
//! * `HZ-CFG-*` 身份校验边界单源(D5:注册/改名/改密的 zod 边界的唯一事实源);
//! * `HZ-BND-*` 数值设置域单源(D5:PUT 合法域 = reader 钳制域 = 下发 bounds);
//! * `HZ-TTFT-*` 首 Token 延迟语义(D11,V-6 裁决:非流式 null 禁 0);
//! * `HZ-BILL-*` 账单明细 11 列出参契约(D10,REQ-08 列集合的服务端一半)。
import { eq, ok, status } from '../lib/util.mjs';

export const meta = { id: 'THZ', title: 'HORIZON 契约门禁(边界/域/TTFT/账单列)' };

/** D5 编译期缺省(与 Rust `*_POLICY_DEFAULT` 同值;改默认须同步本处 = 单源纪律) */
const VALIDATION_DEFAULT = {
  username_min: 4,
  username_max: 7,
  username_charset: 'alnum',
  password_min: 8,
  password_max: 128,
  password_require_upper: true,
  password_require_lower: true,
  password_require_digit: true,
  password_require_symbol: false,
};

/** D5 登记的数值域抽样(键 → [min,max,default];值取自 Rust 登记表) */
const BOUNDS_SAMPLE = {
  batch_limit: [10, 2000, 500],
  page_size_max: [10, 1000, 100],
  jwt_access_ttl_secs: [60, 86400, 900],
  verification_code_length: [4, 10, 6],
  leg_cooldown_secs: [0, 3600, 60],
  username_max_length: [1, 64, 7],
  upstream_connect_timeout_secs: [1, 120, 10],
};

/** REQ-08 账单 11 列 → 出参字段映射(呈现层列头另见 j19 断言) */
const BILLING_COLUMNS = [
  'created_at', 'api_key_name', 'virtual_model_name', 'quote',
  'total_tokens', 'prompt_tokens', 'completion_tokens', 'cached_tokens',
  'ttft_ms', 'latency_ms', 'status',
];

export async function run(ctx) {
  const { http, base, mockBase, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  const alice = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.alice.token });
  const pub = () => http.req(null, 'GET', '/api/v1/public/config', {});

  /**
   * 建「渠道 → 上游模型 → 平台模型 → 路由 → 挂靠计划」全链(T3 `chain` 同径,
   * 本档仅需一枚流式模型 ⇒ 就地最小实现,不跨档共享夹具)。
   * `path` = mock 的故障/形态注入前缀(`/mode-stream` = SSE 帧序列)。
   */
  const chain = async (name, path) => {
    // RADON_V1 D3:平台实例 = 唯一创建入口;夹具经管理端子资源写凭据。
    const ir = await admin('POST', '/api/v1/admin/provider-instances', {
      json: {
        display_name: `hz-${name}`,
        driver_name: 'custom',
        protocols: ['openai-completions', 'openai-responses', 'anthropic-messages'],
        base_url: mockBase + path,
      },
    });
    status(ir, 201, `instance hz-${name}: ${ir.text?.slice(0, 150)}`);
    const pi = ir.json.provider_instance;
    const kr = await admin('POST', `/api/v1/provider-instances/${pi.id}/credentials`, {
      json: { api_key: `k-hz-${name}`, label: 'thz' },
    });
    status(kr, 201, `credential hz-${name}`);
    const pr = await admin('POST', `/api/v1/admin/provider-instances/${pi.id}/models`, {
      json: { vendor_model_id: 'mock-chat' },
    });
    status(pr, 201, `pm hz-${name}`);
    const pm = pr.json.instance_model ?? pr.json.physical_model ?? pr.json;
    const vr = await admin('POST', '/api/v1/admin/virtual-models', {
      json: { name: `hz-vm-${name}`, input_price: 10, output_price: 30, cache_price: 0 },
    });
    status(vr, 201, `vm hz-${name}`);
    const vm = vr.json.virtual_model ?? vr.json;
    const rr = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, {
      json: { physical_model_uid: pm.id },
    });
    status(rr, 201, `route hz-${name}`);
    return vm;
  };

  await t.case('HZ-CFG-01', 'public/config validation 组齐备且等于编译期缺省', async () => {
    const r = await pub();
    status(r, 200, 'public config');
    for (const [key, want] of Object.entries(VALIDATION_DEFAULT)) {
      eq(r.json.validation?.[key], want, `validation.${key}`);
    }
  });

  await t.case('HZ-CFG-02', '改身份策略 → 匿名面即时跟随(零重启零缓存)', async () => {
    const put = await admin('PATCH', '/api/v1/admin/settings', {
      json: { username_max_length: 9, password_require_symbol: true },
    });
    status(put, 200, 'put identity policy');
    const r = await pub();
    eq(r.json.validation.username_max, 9, 'username_max 跟随 settings');
    eq(r.json.validation.password_require_symbol, true, 'require_symbol 跟随 settings');
    // 还原基线(免污染同轨后续任务的注册/改名断言)
    const restore = await admin('PATCH', '/api/v1/admin/settings', {
      json: {
        username_max_length: VALIDATION_DEFAULT.username_max,
        password_require_symbol: VALIDATION_DEFAULT.password_require_symbol,
      },
    });
    status(restore, 200, 'restore identity policy');
  });

  await t.case('HZ-CFG-03', '越界身份策略 → 400 稳定码且整请求零副作用', async () => {
    const before = (await admin('GET', '/api/v1/admin/settings')).json.settings.username_min_length;
    const r = await admin('PATCH', '/api/v1/admin/settings', { json: { username_min_length: 99 } });
    status(r, 400, 'out-of-range username_min_length');
    eq(r.json.error.code, 'invalid_username_policy', '稳定码');
    const after = (await admin('GET', '/api/v1/admin/settings')).json.settings.username_min_length;
    eq(after, before, '越界请求不得部分落库');
  });

  await t.case('HZ-BND-01', 'admin/settings bounds 快照齐备且域自洽', async () => {
    const r = await admin('GET', '/api/v1/admin/settings');
    status(r, 200, 'admin settings');
    const bounds = r.json.settings.bounds ?? {};
    for (const [key, [min, max, def]] of Object.entries(BOUNDS_SAMPLE)) {
      const b = bounds[key];
      eq(b?.min, min, `${key}.min`);
      eq(b?.max, max, `${key}.max`);
      eq(b?.default, def, `${key}.default`);
    }
    for (const [key, b] of Object.entries(bounds)) {
      if (!(b.min <= b.default && b.default <= b.max)) {
        throw new Error(`bounds 域不自洽: ${key} ${JSON.stringify(b)}`);
      }
    }
  });

  await t.case('HZ-BND-02', 'PUT 合法域 = 登记域(越界即 400,不再静默钳制)', async () => {
    const before = (await admin('GET', '/api/v1/admin/settings')).json.settings.leg_cooldown_secs;
    const r = await admin('PATCH', '/api/v1/admin/settings', { json: { leg_cooldown_secs: 5000 } });
    status(r, 400, '冷却时长越界必须拒绝(域 = 0..3600)');
    eq(r.json.error.code, 'invalid_rate_limit', '稳定码');
    const after = (await admin('GET', '/api/v1/admin/settings')).json.settings.leg_cooldown_secs;
    eq(after, before, '零副作用');
  });

  /** 按「本用例专属模型名」锚定日志行(异步上报,禁「查最近的某行」的竞态口径)。
   *  **不得用响应头 `x-request-id`**:IRIDIUM_V1 D2.1/ADR-IR-03 规定内部
   *  `request_id` = 服务端 UUIDv7,客户端头只作 trace 回显,两者不同源。 */
  const waitRowByModel = async (token, vmName, timeoutMs = 15_000) => {
    const dl = Date.now() + timeoutMs;
    for (;;) {
      const r = await http.req(null, 'GET', '/api/v1/usage/logs?page_size=50', { token });
      const hit = (r.json?.data ?? []).find(x => x.virtual_model_name === vmName);
      if (hit) return hit;
      if (Date.now() > dl) throw new Error(`日志行未落(virtual_model_name=${vmName})`);
      await new Promise(res => setTimeout(res, 300));
    }
  };

  await t.case('HZ-TTFT-01', '非流式行 ttft_ms 恒 null(V-6:禁 0)', async () => {
    const vm = await chain('ttft-plain', '');
    const call = await http.req(null, 'POST', '/v1/chat/completions', {
      token: S.alice.token,
      json: { model: vm.name, messages: [{ role: 'user', content: 'hz ttft plain' }] },
    });
    status(call, 200, 'non-stream chat');
    const row = await waitRowByModel(S.alice.token, vm.name);
    eq(row.virtual_model_name, vm.name, '锚定行模型');
    eq(row.ttft_ms, null, '非流式无首 Token 语义 ⇒ null(禁 0)');
    eq(typeof row.latency_ms, 'number', '耗时必须为数字');
  });

  await t.case('HZ-TTFT-02', '流式行 ttft_ms 非负且 ≤ latency_ms', async () => {
    // mock 的 SSE 形态由渠道 base_url 前缀注入(`/mode-stream`)⇒ 现场建一枚流式模型;
    // 直连缺省渠道会拿到 JSON 聚合响应(无帧可闩),那不是流式路径的取证。
    const vm = await chain('sse', '/mode-stream');
    const res = await fetch(`${base}/v1/chat/completions`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', authorization: `Bearer ${S.alice.token}` },
      body: JSON.stringify({
        model: vm.name,
        messages: [{ role: 'user', content: 'hz ttft stream' }],
        stream: true,
      }),
    });
    status({ status: res.status }, 200, 'stream chat');
    eq(res.headers.get('content-type')?.split(';')[0], 'text/event-stream', '必须是 SSE 流');
    const sse = await res.text(); // 读到流尾,确保落账链路走完
    const frames = sse.split('\n').filter(l => l.startsWith('data:')).length;
    const row = await waitRowByModel(S.alice.token, vm.name);
    if (row.ttft_ms === null || row.ttft_ms === undefined) {
      throw new Error(
        `流式行未落 ttft_ms(打点或读出参链路断裂);status=${row.status} lat=${row.latency_ms} `
        + `帧数=${frames} 尾=${sse.slice(-80)}`,
      );
    }
    ok(frames >= 2, `SSE 帧数应 ≥2,实际 ${frames}`);
    if (!(row.ttft_ms >= 0 && row.ttft_ms <= row.latency_ms)) {
      throw new Error(`TTFT ${row.ttft_ms} 应落在 [0, latency=${row.latency_ms}]`);
    }
  });

  await t.case('HZ-BILL-01', '账单明细出参含 11 列契约全字段', async () => {
    const r = await alice('GET', '/api/v1/usage/logs?page_size=1');
    status(r, 200, 'billing logs');
    const row = r.json.data[0];
    if (!row) throw new Error('明细为空(种子未产生调用日志)');
    for (const key of BILLING_COLUMNS) {
      if (!(key in row)) throw new Error(`账单列契约缺字段:${key}`);
    }
  });
}
