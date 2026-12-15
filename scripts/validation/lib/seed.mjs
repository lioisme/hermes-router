//! lib/seed.mjs — 公共幂等种子(全新库一次播种;详见中心入口 §S8)。
//! 产出 ctx.seed:全部角色 token、实体 id、兑换明码、settings 基线快照。

import { ok, eq, status } from './util.mjs';

const ent = (res, key) => (res.json && res.json[key] !== undefined ? res.json[key] : res.json);

export async function seed(ctx) {
  const { http, mockBase, smtpPort } = ctx;
  const S = { raw: {} };

  // ---- 1. 初始管理员(空库首注册即管) ----
  // 注:admin/manager 等命中内置保留用户名(RES 群组),种子一律用 val 前缀非保留名。
  let r = await http.req(null, 'POST', '/api/v1/auth/register', {
    json: { username: 'valadm', password: 'Admin#12345', email: 'admin@example.com' },
  });
  ok(r.status === 201 || r.status === 409, `register admin: ${r.status} ${JSON.stringify(r.json)}`);
  r = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'valadm', password: 'Admin#12345' } });
  status(r, 200, 'admin login');
  S.admin = r.json.access_token;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  r = await http.req(null, 'GET', '/api/v1/auth/me', { token: S.admin });
  S.adminMe = r.json;
  ok(r.json.user.is_initial_admin === true, 'first user is initial admin');
  // auth 节流与业务用例隔离:本进程内放宽 per-IP 阈值(AUTH-34 自行收窄再复归)
  // 并行矩阵里多个旅程会同时为同一用户建钥;默认 10 枚配额会让合法用例 409,
  // 故测试种子把上限放宽(产品默认值不变)。
  await admin('PATCH', '/api/v1/admin/settings', { json: { auth_rate_limit_rpm: 10000, max_api_keys_per_user: 100 } });
  // RADON_V1：旧 `max_producer_connections_per_user` 已随用户自有接入物理退役；
  // 种子不再调该设置（实例由平台创建，用户提交 N 凭证）。

  // ---- 2. 角色用户 ----
  const mk = async (username, email) => {
    const cr = await admin('POST', '/api/v1/admin/users', {
      json: { username, password: 'User#12345', email, email_verified: true },
    });
    ok(cr.status === 201, `create ${username}: ${cr.status} ${JSON.stringify(cr.json).slice(0, 200)}`);
    const user = ent(cr, 'user');
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username, password: 'User#12345' } });
    status(lg, 200, `login ${username}`);
    return { id: user.id, username, token: lg.json.access_token };
  };
  S.manager = await mk('valmgr', 'manager@example.com');
  S.alice = await mk('alice', 'alice@example.com');
  S.bob = await mk('bobby', 'bob@example.com');
  S.carol = await mk('carol', 'carol@example.com');
  r = await admin('PATCH', `/api/v1/admin/users/${S.carol.id}/status`, { json: { is_active: false } });
  status(r, 200, 'disable carol');

  // ---- 3. alice/bob 钱包注资 $25 ----
  // FERRUM_V1:计划/订阅/额度窗整体物理退役 —— 调用前置只剩「钱包足额」,
  // 不再有「先订阅再调用」的授权舞步(所有用户可调所有活跃可路由模型)。
  r = await admin('POST', `/api/v1/admin/users/${S.alice.id}/wallet/adjust`, { json: { amount: 25, memo: 'seed' } });
  status(r, 200, 'wallet adjust');
  // LUTETIUM_V2 令①:「每次调用按模型计费模式与标准价计费 ∧ 钱包足额」⇒ 钱包预授权
  // 是**全调用**的前置(不再只对按量档)。种子的 alice/bob 皆为「可调用用户」语义,
  // 故两者同批注资;读余额的用例一律用**差值**口径(T5 WAL 组),不受初值影响。
  r = await admin('POST', `/api/v1/admin/users/${S.bob.id}/wallet/adjust`, { json: { amount: 25, memo: 'seed' } });
  status(r, 200, 'wallet adjust (bob)');

  // ---- 5. 礼品码 5 × $10 ----
  r = await admin('POST', '/api/v1/admin/marketing/gifts', {
    json: { kind: 'balance', title: 'seed gift', amount_micros: 10_000_000, valid_days: 0 },
  });
  status(r, 200, 'seed gift create');
  S.seedGiftId = r.json.id;
  r = await admin('POST', '/api/v1/admin/marketing/codes', {
    json: { gift_id: S.seedGiftId, title: 'seed batch', quantity: 5 },
  });
  status(r, 200, 'seed gift code batch');
  S.seedBatchId = r.json.id;
  S.redeemCodes = r.json.codes;
  eq(S.redeemCodes.length, 5, 'redeem count');

  // ---- 6. mock 渠道与故障转移渠道 ----
  // RADON_V1 D3:平台实例 = 唯一创建入口(`POST /admin/provider-instances`),
  // 执行腿(channel + endpoint)同事务镜像;管理端只保留子资源细粒度维护。
  const ALLP = ['openai-completions', 'openai-responses', 'anthropic-messages'];
  const mkConn = async (slug, { protocols = ALLP, endpoints = [{ base_url: mockBase }], credentials = [{ api_key: 'k' }], createBase = endpoints[0]?.base_url ?? mockBase }) => {
    // LAWRENCIUM_V1 D1(令①):实例 DTO 不再下发 channel_id(执行腿 = 内部实现)
    // ⇒ 种子全部改走**实例面**:模型 = `POST /admin/provider-instances/{id}/models`;
    // 接入点改排/加腿 = `PATCH /admin/provider-instances/{id}`(ACTINIUM D4 整表替换)。
    // 时序不变式(RADON D7):先以**可通过目录校验**的地址建实例并提交凭证,
    // 再切到目标腿集(恒失败腿后切,否则提交校验先撞 502/422)。
    const cr = await admin('POST', '/api/v1/admin/provider-instances', {
      json: { display_name: slug, driver_name: 'custom', protocols, base_url: createBase },
    });
    ok(cr.status === 201, `instance ${slug}: ${cr.status} ${JSON.stringify(cr.json).slice(0, 200)}`);
    const pi = ent(cr, 'provider_instance');
    const ch = { instance_id: pi.id };
    if (credentials.length > 0) {
      const sub = await http.req(null, 'POST', `/api/v1/provider-instances/${pi.id}/credentials`, {
        token: S.admin,
        json: { label: slug, api_key: credentials[0].api_key },
      });
      ok(sub.status === 201, `credential ${slug}: ${sub.status} ${JSON.stringify(sub.json).slice(0, 200)}`);
    }
    const needsPatch = endpoints.length > 1
      || endpoints[0].base_url !== createBase
      || endpoints[0].priority !== undefined;
    if (needsPatch) {
      const patch = {
        endpoints: endpoints.map((e, i) => ({
          base_url: e.base_url ?? mockBase,
          protocols: e.protocols ?? protocols,
          priority: e.priority ?? (i + 1) * 100,
        })),
      };
      status(await admin('PATCH', `/api/v1/admin/provider-instances/${pi.id}`, { json: patch }), 200, `endpoints ${slug}`);
    }
    return ch;
  };
  S.chA = await mkConn('mock-a', { credentials: [{ api_key: 'mock-key-1' }] });
  // 先用可通过目录校验的 base_url 建实例并提交凭证，再把执行腿切到恒失败腿；
  // 否则提交校验会先撞 `/fail-a/models` 502（RADON D7 的 422 是正确行为）。
  S.chFail = await mkConn('mock-fail', {
    credentials: [{ api_key: 'mock-key-2' }],
    // 建实例用可通过目录校验的 mockBase;凭证落库后再切恒失败腿集(RADON D7 时序)。
    createBase: mockBase,
    endpoints: [
      { base_url: mockBase + '/fail-a', priority: 100 },
      { base_url: mockBase + '/fail-b', priority: 200 },
    ],
  });

  // ---- 7. 上游模型(锚) ----
  const mkPm = async (ch, anchor) => {
    // LAWRENCIUM_V1 D1:上游模型经实例面创建(实例模型行 = 物理模型行,同 id)。
    const pr = await admin('POST', `/api/v1/admin/provider-instances/${ch.instance_id}/models`, {
      json: { vendor_model_id: anchor },
    });
    ok(pr.status === 201, `pm ${anchor}: ${pr.status} ${JSON.stringify(pr.json).slice(0, 200)}`);
    return ent(pr, 'instance_model') ?? pr.json;
  };
  S.pmChat = await mkPm(S.chA, 'mock-chat');
  S.pmResp = await mkPm(S.chA, 'mock-resp');
  S.pmClaude = await mkPm(S.chA, 'mock-claude');
  S.pmFree = await mkPm(S.chA, 'mock-free');
  S.pmImg = await mkPm(S.chA, 'mock-img');
  S.pmFail = await mkPm(S.chFail, 'mock-fail');

  // T3 专用:确定性缓存计费渠道(路径前缀 /p500-c100)· 单协议转换渠道 · 裸渠道
  S.chCache = await mkConn('mock-b', { endpoints: [{ base_url: mockBase + '/p500-c100' }], credentials: [{ api_key: 'k' }] });
  S.pmCache = await mkPm(S.chCache, 'mock-chat');
  S.chAnth = await mkConn('mock-anth', { protocols: ['anthropic-messages'], endpoints: [{ base_url: mockBase }], credentials: [{ api_key: 'k' }] });
  S.pmAnth = await mkPm(S.chAnth, 'mock-anth');
  // 有接入点、零凭据(单驱动无兜底 → 调用期 409 credential_not_set)
  S.chBare = await mkConn('mock-bare', { endpoints: [{ base_url: mockBase }], credentials: [] });
  S.pmBare = await mkPm(S.chBare, 'mock-x');

  // ---- 8. 平台模型 + 路由 ----
  const mkVm = async (name, prices, extra = {}, pm) => {
    const vr = await admin('POST', '/api/v1/admin/virtual-models', {
      json: {
        name, input_price: prices[0], output_price: prices[1], cache_price: prices[2] ?? 0,
        // VERTEX_V1 D1:模态/长度入参随能力感知退役(携带即忽略)
        ...extra,
      },
    });
    ok(vr.status === 201, `vm ${name}: ${vr.status} ${JSON.stringify(vr.json).slice(0, 200)}`);
    const vm = ent(vr, 'virtual_model') ?? vr.json;
    if (pm) {
      const rr = await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, { json: { physical_model_uid: pm.id } });
      ok(rr.status === 201, `route ${name}: ${rr.status} ${JSON.stringify(rr.json).slice(0, 200)}`);
    }
    return vm;
  };
  S.vmChat = await mkVm('vm-chat', [10, 30, 0], {}, S.pmChat);
  S.vmResp = await mkVm('vm-resp', [10, 30, 0], {}, S.pmResp);
  S.vmClaude = await mkVm('vm-claude', [10, 30, 0], {}, S.pmClaude);
  // LAWRENCIUM D8(令⑪):零价模型必须显式 free 档(normal 档带活跃路由须非零价)。
  S.vmFree = await mkVm('vm-free', [0, 0, 0], { model_tier: 'free' }, S.pmFree);
  S.vmImg = await mkVm('vm-img', [10, 30, 0], {}, S.pmImg);
  S.vmFail = await mkVm('vm-fail', [10, 30, 0], {}, S.pmFail);
  S.vmCache = await mkVm('vm-cache', [10, 30, 5], {}, S.pmCache);
  S.vmAnthConv = await mkVm('vm-anthconv', [10, 30, 0], {}, S.pmAnth);
  S.vmBare = await mkVm('vm-bare', [10, 30, 0], {}, S.pmBare);
  // 裸路由(供 no_physical_models_routed)与 failover 策略样例
  S.vmNoRoute = await mkVm('vm-noroute', [10, 30, 0], {}, null);
  S.vmFo = await mkVm('vm-fo', [10, 30, 0], { routing_strategy: 'failover' }, S.pmFail);
  {
    const rr = await admin('POST', `/api/v1/admin/virtual-models/${S.vmFo.id}/routes`, { json: { physical_model_uid: S.pmChat.id, priority: 5 } });
    ok(rr.status === 201, `route vm-fo leg2: ${rr.status} ${JSON.stringify(rr.json).slice(0, 150)}`);
  }
  // FERRUM_V1:平台模型不再挂靠订阅计划(计划域物理退役),可服务集 = 启停 + 路由。

  // ---- 9. OAuth mock 提供方 ----
  r = await admin('POST', '/api/v1/admin/oauth-providers', {
    json: {
      provider: 'mockidp', display_name: 'MockIDP',
      client_id: 'mock-client', client_secret: 'mock-secret',
      config: {
        authorize_url: mockBase + '/oauth/authorize',
        token_url: mockBase + '/oauth/token',
        userinfo_url: mockBase + '/oauth/userinfo',
        scope: '',
      },
      is_enabled: true,
    },
  });
  ok(r.status === 201 || r.status === 200, `oauth provider: ${r.status} ${JSON.stringify(r.json).slice(0, 200)}`);

  // ---- 10. R6 无密码用户(OAuth 自动建号;用户名策略 max=7 → 兜底链短名) ----
  r = await http.req('r6', 'POST', '/api/v1/auth/oauth/mockidp/start', { json: {} });
  status(r, 200, 'oauth start');
  const authorizeUrl = r.json.authorize_url;
  ok(typeof authorizeUrl === 'string' && authorizeUrl.includes('state='), 'authorize_url with state');
  S.oauthAuthorizeUrl = authorizeUrl;
  const state = new URL(authorizeUrl).searchParams.get('state');
  r = await http.req('r6', 'POST', '/api/v1/auth/oauth/mockidp/callback', { json: { code: 'seed-code', state } });
  status(r, 200, 'oauth callback signup');
  S.r6 = { token: r.json.access_token };
  r = await http.req(null, 'GET', '/api/v1/auth/me', { token: S.r6.token });
  status(r, 200, 'r6 me');
  S.r6.id = r.json.user.id;
  S.r6.username = r.json.user.username;
  S.r6.passwordSet = r.json.password_set;
  eq(S.r6.passwordSet, false, 'r6 has no password');

  // ---- 11. 发件条目:可用 SMTP 收件池(DET 取码)+ 错配密码条目(fail-closed 演练) ----
  r = await admin('POST', '/api/v1/admin/mail-senders', {
    json: { label: 'sink', host: '127.0.0.1', port: smtpPort, username: 'sink', password: 'sink-pass', from_address: 'noreply@validation.local', tls: 'none' },
  });
  ok(r.status === 201, `mail sender sink: ${r.status} ${JSON.stringify(r.json).slice(0, 200)}`);
  S.smtpSender = ent(r, 'sender') ?? ent(r, 'mail_sender') ?? r.json;
  r = await admin('POST', '/api/v1/admin/mail-senders', {
    json: { label: 'broken', host: '127.0.0.1', port: 1, username: 'u', password: 'wrong-pass', from_address: 'seed@example.com', tls: 'none' },
  });
  ok(r.status === 201, `mail sender: ${r.status} ${JSON.stringify(r.json).slice(0, 200)}`);
  S.mailBroken = ent(r, 'sender') ?? ent(r, 'mail_sender') ?? r.json;

  // ---- 11.5 BISMUTH_V1 支付面:总闸开 + 一枚密钥已知的 EPay 通道 ----
  // 密钥/ PID 在此登记并由旅程自算 md5 签名 ⇒ 回调可在离线沙箱里走完
  // 「创建 → 通知 → 结算 → 到账」全链(无外网、无真实 PSP;J27 的判据是我们自己的
  // 状态机与呈现面,不是 PSP 行为)。`api_base_url` 用不可路由域,提交腿由
  // Playwright `page.route` 拦截(跳转型导航,断言「去了该去的地方」)。
  r = await admin('PATCH', '/api/v1/admin/settings', {
    json: { payment_enabled: true, payment_checkout_guard_bypassed: true },
  });
  // SAMARIUM D9:e2e 通道域不可解析(epay.invalid.test)+ checkout 载体守卫 ⇒
  // 测试面显式豁免(同一 settings 键,与内网自建 PSP 同语义)
  ok(r.status === 200, `payment gate: ${r.status} ${JSON.stringify(r.json).slice(0, 200)}`);
  r = await admin('POST', '/api/v1/admin/payment-providers', {
    json: {
      kind: 'epay', name: 'e2e-epay', api_base_url: 'http://epay.invalid.test',
      pid: '1001', secret: 'e2e-epay-secret', currency: 'usd', enabled: true,
    },
  });
  ok(r.status === 201, `epay provider: ${r.status} ${JSON.stringify(r.json).slice(0, 200)}`);
  S.epayProvider = ent(r, 'provider');
  S.payment = {
    providerId: S.epayProvider.id,
    pid: '1001',
    secret: 'e2e-epay-secret',
    checkoutHost: 'epay.invalid.test',
  };

  // J6/J7/J8/J13 用量与账单数据:alice 真实调用落账(chat ×2 + 缓存命中 ×1)
  for (let i = 0; i < 2; i += 1) {
    r = await http.req(null, 'POST', '/v1/chat/completions', { token: S.alice.token, json: { model: 'vm-chat', messages: [{ role: 'user', content: 'hello' }] } });
    status(r, 200, `alice chat #${i + 1}`);
  }
  r = await http.req(null, 'POST', '/v1/chat/completions', { token: S.alice.token, json: { model: 'vm-cache', messages: [{ role: 'user', content: 'cache me' }] } });
  status(r, 200, 'alice cache chat');

  r = await admin('GET', '/api/v1/admin/settings');
  status(r, 200, 'settings baseline');
  S.settingsBaseline = r.json.settings ?? r.json;

  return S;
}
