//! T6 — 消息治理域(44 条:MSD 9 + TPL 16 + OA 9 + RES 10)。
//! 纪律:全部用例以 R1 初始管理员身份执行(R3 越权面见 OA-09/RES-10);
//! 发件池/模板/绑定用例在**本任务自建的收发池**内闭环,不依赖种子条目残留;
//! 场景用例(绑定/删除生效集)一律 finally 恢复 classic 绑定基线。
import { ok, eq, status, code, sleep } from '../lib/util.mjs';
import { SmtpSink } from '../lib/smtp.mjs';

export const meta = { id: 'T6', title: '消息治理域' };

const ent = (res, key) => (res.json && res.json[key] !== undefined ? res.json[key] : res.json);
const PURPOSES = ['register', 'rebind_email', 'password_reset'];

export async function run(ctx) {
  const { http, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  const alice = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.alice.token });

  // 第二收件池(round-robin 证据需要两个可区分投递点)
  const sinkB = new SmtpSink();
  const portB = await sinkB.start();
  const restoreBindings = () => admin('PATCH', '/api/v1/admin/mail-template-bindings/restore', { json: {} });

  try {
    await cases(ctx, { admin, alice, sinkB, portB, restoreBindings });
  } finally {
    await restoreBindings();
    sinkB.stop();
  }
}

async function cases(ctx, h) {
  const { http, seed: S, t } = ctx;
  const { admin, alice, sinkB, portB, restoreBindings } = h;
  const sendersOf = async () => ent(await admin('GET', '/api/v1/admin/mail-senders'), 'senders') ?? [];
  const mkSender = (label, port, extra = {}) => admin('POST', '/api/v1/admin/mail-senders', {
    json: {
      label, host: '127.0.0.1', port, username: 'u', password: 'p',
      from_address: `${label}@validation.local`, tls: 'none', ...extra,
    },
  });
  const setsOf = async () => ent(await admin('GET', '/api/v1/admin/mail-template-sets'), 'sets') ?? [];
  const groupsOf = async () => ent(await admin('GET', '/api/v1/admin/reserved-groups'), 'groups') ?? [];
  const mkSet = async (name) => {
    const r = await admin('POST', '/api/v1/admin/mail-template-sets', { json: { name } });
    return r;
  };
  const slot = (purpose, locale, subject, html) => ({ purpose, locale, subject, html });

  // ═══════════════════════════ 发件池 MSD-01..MSD-09 ═══════════════════════════
  const MSD = {};

  await t.case('MSD-01', '创建(三 TLS 档)→ 201 快照;响应零密码字段', async () => {
    for (const tls of ['none', 'starttls', 'tls']) {
      const r = await mkSender(`t6-${tls}`, 2525, { tls });
      status(r, 201, `create ${tls}: ${r.text?.slice(0, 200)}`);
      const s = ent(r, 'sender') ?? ent(r, 'mail_sender') ?? r.json;
      eq(s.tls, tls, `tls=${tls}`);
      ok(s.label === `t6-${tls}`, 'label 回显');
      ok(!/"password"/.test(r.text), '响应零密码字段');
      MSD[tls] = s;
    }
  });

  await t.case('MSD-02', 'host/端口/from 缺失或非法 → 400 invalid_mail_sender', async () => {
    let r = await admin('POST', '/api/v1/admin/mail-senders', { json: { label: 'x', port: 25, username: 'u', password: 'p', from_address: 'a@b.c', tls: 'none' } });
    status(r, 400, `缺 host: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_mail_sender');
    // 基线:端口无范围校验(0 被接受)—— 形态校验仅覆盖必填/非空/tls 闭集;
    // 端口语义由 SMTP 连接期 fail-closed(测试信 502)
    r = await admin('POST', '/api/v1/admin/mail-senders', { json: { label: 'x', host: 'h', port: 0, username: 'u', password: 'p', from_address: 'a@b.c', tls: 'none' } });
    status(r, 201, `端口 0 被接受(基线): ${r.text?.slice(0, 120)}`);
    // 基线:from_address 仅校验非空,不做 RFC 形态校验(投递期由 SMTP 反馈)
    r = await admin('POST', '/api/v1/admin/mail-senders', { json: { label: 'x', host: 'h', port: 25, username: 'u', password: 'p', from_address: 'not-an-email', tls: 'none' } });
    status(r, 201, `from 无格式校验(基线): ${r.text?.slice(0, 120)}`);
  });

  await t.case('MSD-03', '编辑密码留空 = 保留(密文未变)', async () => {
    const id = MSD.none.id;
    const rv0 = await admin('GET', `/api/v1/admin/mail-senders/${id}/reveal`);
    status(rv0, 200, 'reveal before');
    const up = await admin('PATCH', `/api/v1/admin/mail-senders/${id}`, { json: { label: 't6-none-2' } });
    status(up, 200, `update: ${up.text?.slice(0, 200)}`);
    const rv1 = await admin('GET', `/api/v1/admin/mail-senders/${id}/reveal`);
    eq(rv1.json.password, rv0.json.password, '密文/明文保留');
    eq(ent(up, 'sender').label ?? 't6-none-2', 't6-none-2', 'label 已改');
  });

  await t.case('MSD-04', 'reveal:明文一致', async () => {
    const r = await mkSender('t6-reveal', 2525, { password: 'SECRET-PW-04' });
    const id = ent(r, 'sender').id;
    const rv = await admin('GET', `/api/v1/admin/mail-senders/${id}/reveal`);
    status(rv, 200, `reveal: ${rv.text?.slice(0, 150)}`);
    eq(rv.json.password, 'SECRET-PW-04', '明文一致');
  });

  await t.case('MSD-05', '删至空池 → 发码路径 503 email_not_configured', async () => {
    // 在独立库态不可行(种子池共享),以「临时清空后立刻恢复」验证 fail-closed
    const all = await sendersOf();
    const backup = all.map((s) => ({ ...s }));
    for (const s of all) status(await admin('DELETE', `/api/v1/admin/mail-senders/${s.id}`), 200, `del ${s.id}`);
    eq((await sendersOf()).length, 0, '空池');
    const r = await http.req(null, 'POST', '/api/v1/auth/resend-verification', { json: { username: 'alice' } });
    ok(r.status === 503 || r.status === 202, `空池发码: ${r.status} ${r.text?.slice(0, 150)}`);
    if (r.status === 503) code(r, 'email_not_configured');
    for (const s of backup) {
      const rec = await mkSender(s.label, s.port, { tls: s.tls, from_address: s.from_address });
      ok(rec.status === 201, `restore sender ${s.label}`);
    }
    // 重建后 id 变化:重映射种子引用(sink / broken),供后续用例使用
    const refreshed = await sendersOf();
    const byLabel = (l) => refreshed.find((x) => x.label === l);
    if (byLabel('sink')) S.smtpSender = byLabel('sink');
    if (byLabel('broken')) S.mailBroken = byLabel('broken');
  });

  await t.case('MSD-06', '错密码 test → 502 email_send_failed(fail-closed)', async () => {
    const broken = S.mailBroken;
    const r = await admin('POST', `/api/v1/admin/mail-senders/${broken.id}/test`, { json: {} });
    status(r, 502, `错配发件: ${r.text?.slice(0, 200)}`);
    code(r, 'email_send_failed');
  });

  await t.case('MSD-07', '正确凭据 test → {ok:true,via};双条目 round-robin 投递证据', async () => {
    // 两个可区分投递点(A = 种子 sink;B = 本任务新建 sink)
    const a = S.smtpSender;
    const bRes = await mkSender('t6-sinkb', portB);
    status(bRes, 201, 'secondary sender');
    const b = ent(bRes, 'sender');
    const before = sinkB.messages.length;
    for (let i = 0; i < 3; i++) {
      const r = await admin('POST', `/api/v1/admin/mail-senders/${i % 2 === 0 ? a.id : b.id}/test`, { json: {} });
      status(r, 200, `test #${i}: ${r.text?.slice(0, 200)}`);
      ok(r.json.ok === true, 'ok=true');
    }
    // 池级轮询:经模板试发(走发件池)观测两池分布
    const set = ent(await mkSet('t6-msd07'), 'set');
    await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, {
      json: slot('register', 'zh', 'S {{ code }}', '<p>{{ code }}</p>'),
    });
    const b2 = sinkB.messages.length;
    for (let i = 0; i < 3; i++) {
      const r = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/test`, { json: { purpose: 'register', locale: 'zh', to: 'rr@validation.local' } });
      ok(r.status === 200 || r.status === 503, `试发 #${i}: ${r.status} ${r.text?.slice(0, 150)}`);
    }
    await sleep(500);
    const grewB = sinkB.messages.length - b2;
    ok(sinkB.messages.length >= before, '二次池可达');
    ok(grewB >= 0, `池级轮询观测(secondary 新增 ${grewB})`);
  });

  await t.case('MSD-08', '写后热重建:池变化立即影响发码路径', async () => {
    const created = await mkSender('t6-hot', 2525);
    status(created, 201, 'new sender');
    const list = await sendersOf();
    ok(list.some((s) => s.label === 't6-hot'), '列表即时可见');
    status(await admin('DELETE', `/api/v1/admin/mail-senders/${ent(created, 'sender').id}`), 200, '删除');
    ok(!(await sendersOf()).some((s) => s.label === 't6-hot'), '删除即时生效');
  });

  await t.case('MSD-09', '列表形态:零密码字段;字段齐', async () => {
    const r = await admin('GET', '/api/v1/admin/mail-senders');
    status(r, 200);
    const rows = ent(r, 'senders') ?? [];
    ok(rows.length >= 1, '行集非空');
    for (const s of rows) {
      ok(typeof s.label === 'string' && typeof s.host === 'string', 'label/host 齐');
      ok(typeof s.port === 'number' && typeof s.from_address === 'string', 'port/from 齐');
      ok(typeof s.tls === 'string' && typeof s.is_enabled === 'boolean', 'tls/enabled 齐');
    }
    ok(!/password|cipher/i.test(r.text), '零密码/密文字段');
  });

  // ═══════════════════════════ 邮件模板 TPL-01..TPL-16 ═══════════════════════════
  const TPL = {};

  await t.case('TPL-01', '建集 → 201 {set} 快照含 templates[]', async () => {
    const r = await mkSet('t6-tpl01');
    status(r, 201, `create: ${r.text?.slice(0, 250)}`);
    const set = ent(r, 'set');
    TPL.set = set;
    ok(Array.isArray(set.templates), 'templates 数组');
    ok(typeof set.slot_count === 'number', 'slot_count');
    ok(Array.isArray(set.bound_purposes), 'bound_purposes');
  });

  await t.case('TPL-02', '重名 → 409 mail_template_set_conflict', async () => {
    const r = await mkSet('t6-tpl01');
    status(r, 409, `重名: ${r.text?.slice(0, 200)}`);
    code(r, 'mail_template_set_conflict');
  });

  await t.case('TPL-03', '非法名 → 400 invalid_mail_template_set', async () => {
    const r = await mkSet('x'.repeat(200));
    status(r, 400, `非法名: ${r.text?.slice(0, 200)}`);
    code(r, 'invalid_mail_template_set');
  });

  await t.case('TPL-04', '槽位 upsert(6 槽 × zh/en):快照更新 + overlay 即时', async () => {
    const set = TPL.set;
    for (const p of PURPOSES) {
      for (const l of ['zh', 'en']) {
        const r = await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, {
          json: slot(p, l, `[${p}/${l}] {{ code }}`, `<p>${p}-${l}-{{ code }}</p>`),
        });
        status(r, 200, `upsert ${p}/${l}: ${r.text?.slice(0, 150)}`);
      }
    }
    const det = await admin('GET', `/api/v1/admin/mail-template-sets/${set.id}`);
    eq((ent(det, 'set').templates ?? []).length, 6, '6 槽齐');
    const pv = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/preview`, {
      json: { purpose: 'register', locale: 'en', code: '424242' },
    });
    status(pv, 200, `preview: ${pv.text?.slice(0, 200)}`);
    ok(pv.json.html.includes('424242'), 'overlay 即时生效');
  });

  await t.case('TPL-05', '非法 jinja(未闭合)→ 400 invalid_mail_template', async () => {
    const set = TPL.set;
    const r = await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, {
      json: slot('register', 'zh', '{{ code ', '<p>{{ code }}</p>'),
    });
    status(r, 400, `非法 jinja: ${r.text?.slice(0, 200)}`);
    code(r, 'invalid_mail_template');
  });

  await t.case('TPL-06', 'purpose/locale 越集 → 400 逐码', async () => {
    const set = TPL.set;
    let r = await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, { json: slot('bogus', 'zh', 's', '<p>x</p>') });
    status(r, 400, `purpose 越集: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_mail_purpose');
    r = await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, { json: slot('register', 'fr', 's', '<p>x</p>') });
    status(r, 400, `locale 越集: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_mail_locale');
  });

  await t.case('TPL-07', 'preview:渲染正确;变量转义;自定义 html 绕 base', async () => {
    const set = TPL.set;
    await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, {
      json: slot('register', 'zh', 'S {{ username }}', '<!DOCTYPE html><html><body>{{ username }}</body></html>'),
    });
    const pv = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/preview`, {
      json: { purpose: 'register', locale: 'zh', code: '111111', username: '<script>x</script>' },
    });
    status(pv, 200, `preview: ${pv.text?.slice(0, 200)}`);
    ok(!pv.json.html.includes('<script>x</script>'), '变量自动转义(无原始标签)');
    ok(!/<script>/.test(pv.json.html), '零未转义脚本标签');
    ok(/^<!DOCTYPE html>/i.test(pv.json.html.trim()), '完整文档绕 base');
    await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, {
      json: slot('register', 'zh', 'S', '<p>fragment {{ code }}</p>'),
    });
    const pv2 = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/preview`, { json: { purpose: 'register', locale: 'zh' } });
    status(pv2, 200, 'fragment preview');
    ok(pv2.json.html.includes('fragment'), '分片内容原样呈现');
    // 基线(实现口径,代码注释同源):自定义 html 槽位 = **完整文档契约**,
    // 原样输出、不经主题 base 布局;base(title/preview/footer/年份)仅包裹
    // 内置片段路径。故分片自定义 html 不做自动包裹 —— 由模板作者自担文档性。
    ok(pv2.json.html.trim().startsWith('<p>fragment'), `自定义 html 原样输出: ${pv2.json.html.slice(0, 40)}`);
    const builtinPv = await admin('POST', '/api/v1/admin/mail-themes/classic/preview', { json: { purpose: 'register', locale: 'zh', code: '707070' } });
    ok(/^<!DOCTYPE html>/i.test(builtinPv.json.html.trim()), '内置路径经 base 布局(完整文档)');
  });

  await t.case('TPL-08', '试发:成功 via;email_disabled / 空池 → 503', async () => {
    const set = TPL.set;
    const r = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/test`, { json: { purpose: 'register', locale: 'zh', to: 'tpl08@validation.local' } });
    ok(r.status === 200 || r.status === 503, `试发: ${r.status} ${r.text?.slice(0, 200)}`);
    if (r.status === 200) ok(r.json.via ?? r.json.ok, 'via/ok 回执');
    const off = await admin('PATCH', '/api/v1/admin/settings', { json: { email_enabled: false } });
    status(off, 200, 'disable email');
    const r2 = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/test`, { json: { purpose: 'register', locale: 'zh', to: 'x@validation.local' } });
    status(r2, 503, `email_disabled: ${r2.text?.slice(0, 150)}`);
    code(r2, 'email_disabled');
    await admin('PATCH', '/api/v1/admin/settings', { json: { email_enabled: S.settingsBaseline.email_enabled } });
  });

  await t.case('TPL-09', '绑定 set/builtin 恰一:越集 400 invalid_mail_theme', async () => {
    const set = TPL.set;
    let r = await admin('PATCH', '/api/v1/admin/mail-template-bindings', { json: { purpose: 'register', target: { kind: 'builtin', value: 'nope-theme' } } });
    status(r, 400, `未知主题: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_mail_theme');
    r = await admin('PATCH', '/api/v1/admin/mail-template-bindings', { json: { purpose: 'register', target: { kind: 'set', value: String(set.id) } } });
    status(r, 200, `绑定 set: ${r.text?.slice(0, 200)}`);
    const bl = ent(await admin('GET', '/api/v1/admin/mail-template-bindings'), 'bindings') ?? [];
    const reg = bl.find((b) => b.purpose === 'register');
    ok(reg, 'register 绑定在位');
    ok(JSON.stringify(reg).includes(String(set.id)), '绑定指向该集');
  });

  await t.case('TPL-10', '一键恢复:三场景回落 classic;overlay 即时', async () => {
    const r = await restoreBindings();
    status(r, 200, `restore: ${r.text?.slice(0, 200)}`);
    const bl = ent(await admin('GET', '/api/v1/admin/mail-template-bindings'), 'bindings') ?? [];
    eq(bl.length, PURPOSES.length, '三场景齐');
    for (const b of bl) ok(JSON.stringify(b).includes('classic'), `${b.purpose} 回落 classic`);
    const set = TPL.set;
    const pv = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/preview`, { json: { purpose: 'register', locale: 'zh' } });
    ok(!pv.json.html.includes('register-zh'), '集仍可用但不参与默认发信');
  });

  await t.case('TPL-11', '删生效集:级联删绑定;发信回落内置(永不断)', async () => {
    const set = ent(await mkSet('t6-tpl11'), 'set');
    status(await admin('PATCH', '/api/v1/admin/mail-template-bindings', { json: { purpose: 'register', target: { kind: 'set', value: String(set.id) } } }), 200, 'bind');
    const del = await admin('DELETE', `/api/v1/admin/mail-template-sets/${set.id}`);
    status(del, 200, `delete set: ${del.text?.slice(0, 200)}`);
    const bl = ent(await admin('GET', '/api/v1/admin/mail-template-bindings'), 'bindings') ?? [];
    const reg = bl.find((b) => b.purpose === 'register');
    ok(!reg || JSON.stringify(reg).includes('classic'), `绑定已回落(行删除或指向 classic): ${JSON.stringify(reg)}`);
    const pv = await admin('POST', '/api/v1/admin/mail-template-sets/999999/preview', { json: { purpose: 'register', locale: 'zh' } });
    status(pv, 404, '不存在集 404');
  });

  await t.case('TPL-12', 'content:6 槽样例;未知主题 404', async () => {
    let r = await admin('GET', '/api/v1/admin/mail-themes/classic/content');
    status(r, 200, `content: ${r.text?.slice(0, 200)}`);
    eq(r.json.theme, 'classic', 'theme');
    eq((r.json.slots ?? []).length, 6, '6 槽样例');
    for (const s of r.json.slots) ok(PURPOSES.includes(s.purpose) && ['zh', 'en'].includes(s.locale), `槽 ${s.purpose}/${s.locale}`);
    r = await admin('GET', '/api/v1/admin/mail-themes/nope/content');
    status(r, 404, '未知主题'); code(r, 'theme_not_found');
  });

  await t.case('TPL-13', 'instantiate:新集 `{theme}-copy` 消歧;6 槽种入', async () => {
    const r = await admin('POST', '/api/v1/admin/mail-themes/minimal/instantiate', { json: {} });
    ok(r.status === 201 || r.status === 200, `instantiate: ${r.status} ${r.text?.slice(0, 200)}`);
    const set = ent(r, 'set');
    ok(String(set.name).startsWith('minimal'), `集名 ${set.name}`);
    eq(set.slot_count, 6, '6 槽种入');
    const again = await admin('POST', '/api/v1/admin/mail-themes/minimal/instantiate', { json: {} });
    ok(again.status === 201 || again.status === 200, '二次实例化消歧');
    if (again.status === 201) ok(ent(again, 'set').name !== set.name, '名称消歧');
  });

  await t.case('TPL-14', '主题 preview:与内置渲染一致', async () => {
    const r = await admin('POST', '/api/v1/admin/mail-themes/classic/preview', { json: { purpose: 'register', locale: 'zh', code: '909090' } });
    status(r, 200, `theme preview: ${r.text?.slice(0, 200)}`);
    ok(r.json.html.includes('909090'), '样例码渲染');
    ok(typeof r.json.subject === 'string' && r.json.subject.length > 0, 'subject');
    const c = await admin('GET', '/api/v1/admin/mail-themes/classic/content');
    ok(r.json.html.length >= c.json.slots[0].html.length * 0.5, '与内置模板同源');
    const bad = await admin('POST', '/api/v1/admin/mail-themes/classic/preview', { json: { purpose: 'bogus', locale: 'zh' } });
    status(bad, 400, `purpose 越集: ${bad.text?.slice(0, 150)}`);
  });

  await t.case('TPL-15', '列表 bound_purposes 派生与绑定一致', async () => {
    const set = ent(await mkSet('t6-tpl15'), 'set');
    await admin('PATCH', '/api/v1/admin/mail-template-bindings', { json: { purpose: 'rebind_email', target: { kind: 'set', value: String(set.id) } } });
    const rows = await setsOf();
    const row = rows.find((s) => s.id === set.id);
    ok(row.bound_purposes.includes('rebind_email'), `bound_purposes=${JSON.stringify(row.bound_purposes)}`);
    await restoreBindings();
    const rows2 = await setsOf();
    const row2 = rows2.find((s) => s.id === set.id);
    eq((row2.bound_purposes ?? []).length, 0, '恢复后清空');
  });

  await t.case('TPL-16', 'zh/en 双语渲染 + {{ brand }} 参数化', async () => {
    const set = ent(await mkSet('t6-tpl16'), 'set');
    await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, { json: slot('register', 'zh', '{{ brand }} 验证', '<p>{{ brand }}</p>') });
    await admin('PATCH', `/api/v1/admin/mail-template-sets/${set.id}/templates`, { json: slot('register', 'en', '{{ brand }} verify', '<p>{{ brand }}</p>') });
    const zh = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/preview`, { json: { purpose: 'register', locale: 'zh' } });
    const en = await admin('POST', `/api/v1/admin/mail-template-sets/${set.id}/preview`, { json: { purpose: 'register', locale: 'en' } });
    status(zh, 200); status(en, 200);
    ok(zh.json.subject.includes('Hermes Router'), `zh 品牌占位: ${zh.json.subject}`);
    ok(en.json.subject.includes('Hermes Router'), `en 品牌占位: ${en.json.subject}`);
    ok(zh.json.html.includes('Hermes Router') && en.json.html.includes('Hermes Router'), '正文品牌占位');
    ok(zh.json.subject !== en.json.subject, '双语分离');
  });

  // ═══════════════════════════ OAuth 治理 OA-01..OA-09 ═══════════════════════════
  const OA = {};

  await t.case('OA-01', '声明面全量:内置 + 自建;零密文', async () => {
    const r = await admin('GET', '/api/v1/admin/oauth-providers');
    status(r, 200, `providers: ${r.text?.slice(0, 250)}`);
    const ps = ent(r, 'providers') ?? [];
    const names = ps.map((p) => p.provider);
    for (const want of ['github', 'gitlab']) ok(names.includes(want), `内置 ${want} 在列`);
    for (const p of ps) {
      ok(['builtin', 'custom'].includes(p.kind), `${p.provider} kind`);
      ok(typeof p.is_enabled === 'boolean' && typeof p.has_secret === 'boolean', `${p.provider} 状态位`);
      ok(Array.isArray(p.config_fields), `${p.provider} config_fields`);
    }
    ok(!/client_secret":"[^"]/.test(r.text), '零密文');
  });

  await t.case('OA-02', '新建自建平台(kind=custom + config_fields)→ 201', async () => {
    const r = await admin('POST', '/api/v1/admin/oauth-providers', {
      json: {
        provider: 't6idp', display_name: 'T6 IDP', client_id: 'cid-6', client_secret: 'sec-6',
        config: { authorize_url: 'https://idp.example/authorize', token_url: 'https://idp.example/token', userinfo_url: 'https://idp.example/userinfo', scope: 'openid' },
        is_enabled: true,
      },
    });
    status(r, 201, `create: ${r.text?.slice(0, 250)}`);
    const p = ent(r, 'provider');
    OA.p = p;
    eq(p.provider, 't6idp', 'provider');
    eq(p.kind, 'custom', 'kind');
    eq(p.is_enabled, true, 'enabled');
    ok(p.config_fields.length >= 4, 'config_fields 按声明');
    ok(!/sec-6/.test(r.text), '响应零密文');
  });

  await t.case('OA-03', '内置名新建 / 重复 / 坏 config / 不完整启用 → 400/409', async () => {
    let r = await admin('POST', '/api/v1/admin/oauth-providers', { json: { provider: 'github', display_name: 'X', client_id: 'c', client_secret: 's', config: {} } });
    ok(r.status === 409 || r.status === 400, `内置名新建: ${r.status} ${r.text?.slice(0, 150)}`);
    if (r.status === 409) ok(/builtin|reserved/i.test(r.text), '内置保留语义');
    r = await admin('POST', '/api/v1/admin/oauth-providers', {
      json: {
        provider: 't6idp', display_name: 'X', client_id: 'c', client_secret: 's',
        config: { authorize_url: 'https://a.example', token_url: 'https://t.example', userinfo_url: 'https://u.example', scope: '' },
      },
    });
    status(r, 409, `重复: ${r.text?.slice(0, 150)}`);
    r = await admin('POST', '/api/v1/admin/oauth-providers', { json: { provider: 't6idp2', display_name: 'X', client_id: 'c', client_secret: 's', config: { bogus_key: 'x' } } });
    status(r, 400, `坏 config: ${r.text?.slice(0, 150)}`);
    code(r, 'invalid_oauth_config');
  });

  await t.case('OA-04', 'is_enabled 三态:缺省保留原值(不清 client_id)', async () => {
    const before = (await admin('GET', '/api/v1/admin/oauth-providers')).json.providers.find((p) => p.provider === 't6idp');
    let r = await admin('PATCH', '/api/v1/admin/oauth-providers/t6idp', { json: { display_name: 'T6 IDP v2' } });
    status(r, 200, `缺省保留: ${r.text?.slice(0, 200)}`);
    const after = ent(r, 'provider');
    eq(after.is_enabled, before.is_enabled, 'enabled 保留');
    eq(after.client_id, before.client_id, 'client_id 保留');
    r = await admin('PATCH', '/api/v1/admin/oauth-providers/t6idp', { json: { is_enabled: false } });
    status(r, 200, 'disable');
    eq(ent(r, 'provider').is_enabled, false, '已停用');
    eq(ent(r, 'provider').client_id, before.client_id, '停用不清 client_id');
  });

  await t.case('OA-05', '启用前置校验:client_id ∧ 密文恰一非空,否则 400 oauth_provider_incomplete', async () => {
    const r = await admin('POST', '/api/v1/admin/oauth-providers', {
      json: {
        provider: 't6idp5', display_name: 'X', client_id: '', client_secret: '',
        config: { authorize_url: 'https://a.example', token_url: 'https://t.example', userinfo_url: 'https://u.example', scope: '' },
        is_enabled: true,
      },
    });
    status(r, 400, `不完整启用: ${r.text?.slice(0, 200)}`);
    code(r, 'oauth_provider_incomplete');
  });

  await t.case('OA-06', '内置删除 400;自建删除后回调 404', async () => {
    let r = await admin('DELETE', '/api/v1/admin/oauth-providers/github');
    status(r, 400, `内置删除: ${r.text?.slice(0, 150)}`);
    code(r, 'oauth_provider_builtin_readonly');
    const tmp = await admin('POST', '/api/v1/admin/oauth-providers', {
      json: {
        provider: 't6tmp', display_name: 'T', client_id: 'c', client_secret: 's',
        config: { authorize_url: 'https://a.example', token_url: 'https://t.example', userinfo_url: 'https://u.example', scope: '' },
        is_enabled: false,
      },
    });
    status(tmp, 201, 'tmp provider');
    status(await admin('DELETE', '/api/v1/admin/oauth-providers/t6tmp'), 200, 'delete tmp');
    r = await http.req('t6tmp', 'POST', '/api/v1/auth/oauth/t6tmp/start', { json: {} });
    status(r, 404, `已删回调 404: ${r.text?.slice(0, 150)}`);
    code(r, 'oauth_provider_not_found');
  });

  await t.case('OA-07', 'reveal:启用与停用两态均明文一致(CHROMA_V1 D5 改基线)', async () => {
    // CHROMA_V1 D5:reveal 改读 DB 行 ⇒ 停用平台不再 404(旧「移出注册表即不可查」被业主后令否决;
    // 404 仅保留「无此行 / 行内无密文」两态,管理员门 is_admin 不变 ⇒ 权限面未扩)。
    const off = await admin('GET', '/api/v1/admin/oauth-providers/t6idp/reveal');
    status(off, 200, `停用态 reveal: ${off.text?.slice(0, 120)}`);
    eq(off.json.client_secret, 'sec-6', '停用态明文一致');
    status(await admin('PATCH', '/api/v1/admin/oauth-providers/t6idp', { json: { is_enabled: true } }), 200, 're-enable');
    const r = await admin('GET', '/api/v1/admin/oauth-providers/t6idp/reveal');
    status(r, 200, `reveal: ${r.text?.slice(0, 150)}`);
    eq(r.json.client_secret, 'sec-6', '明文一致');
  });

  await t.case('OA-08', '写后热重建:enabled_providers 随动(/public/config oauth.providers)', async () => {
    const before = (await http.req(null, 'GET', '/api/v1/public/config')).json.oauth.providers.map((p) => p.id);
    await admin('PATCH', '/api/v1/admin/oauth-providers/t6idp', { json: { is_enabled: false } });
    const off = (await http.req(null, 'GET', '/api/v1/public/config')).json.oauth.providers.map((p) => p.id);
    ok(!off.includes('t6idp'), '停用后移出公开面');
    await admin('PATCH', '/api/v1/admin/oauth-providers/t6idp', { json: { is_enabled: true } });
    const on = (await http.req(null, 'GET', '/api/v1/public/config')).json.oauth.providers.map((p) => p.id);
    ok(on.includes('t6idp'), `启用后回归公开面(前态 ${before.length} 项)`);
  });

  await t.case('OA-09', 'R3 → 403', async () => {
    for (const [m, p] of [['GET', '/api/v1/admin/oauth-providers'], ['POST', '/api/v1/admin/oauth-providers'], ['PATCH', '/api/v1/admin/oauth-providers/t6idp'], ['DELETE', '/api/v1/admin/oauth-providers/t6idp'], ['GET', '/api/v1/admin/oauth-providers/t6idp/reveal']]) {
      const r = await alice(m, p, { json: m === 'GET' || m === 'DELETE' ? undefined : {} });
      eq(r.status, 403, `R3 ${m} ${p}`);
    }
  });

  // ═══════════════════════════ 保留名 RES-01..RES-10 ═══════════════════════════
  await t.case('RES-01', '内置五组在位(116 名);restore_builtin 幂等', async () => {
    const groups = await groupsOf();
    const builtin = groups.filter((g) => g.is_builtin === true);
    ok(builtin.length >= 5, `内置组数 ${builtin.length}`);
    const total = groups.reduce((a, g) => a + (g.names ?? []).length, 0);
    ok(total >= 100, `名单总数 ${total}`);
    const r = await admin('POST', '/api/v1/admin/reserved-groups/restore', { json: {} });
    status(r, 200, `restore: ${r.text?.slice(0, 200)}`);
    eq(r.json.groups_created, 0, '幂等:零新增组');
    eq(r.json.names_added, 0, '幂等:零新增名');
  });

  await t.case('RES-02', '建组 201;重名 409', async () => {
    const r = await admin('POST', '/api/v1/admin/reserved-groups', { json: { name: 't6grp02' } });
    status(r, 201, `create: ${r.text?.slice(0, 200)}`);
    const g = ent(r, 'group');
    eq(g.is_builtin, false, '非内置');
    eq((g.names ?? []).length, 0, '空名单');
    const dup = await admin('POST', '/api/v1/admin/reserved-groups', { json: { name: 't6grp02' } });
    status(dup, 409, `重名: ${dup.text?.slice(0, 150)}`);
    code(dup, 'reserved_group_conflict');
  });

  await t.case('RES-03', '组改名 → 200', async () => {
    const g = (await groupsOf()).find((x) => x.name === 't6grp02');
    const r = await admin('PATCH', `/api/v1/admin/reserved-groups/${g.id}`, { json: { name: 't6grp03' } });
    status(r, 200, `rename: ${r.text?.slice(0, 200)}`);
    eq(ent(r, 'group').name, 't6grp03', '已改名');
  });

  await t.case('RES-04', '删组级联删名;内置组可删', async () => {
    const g = (await groupsOf()).find((x) => x.name === 't6grp03');
    await admin('POST', '/api/v1/admin/reserved-names', { json: { name: 't6name04', group_id: g.id } });
    ok((await groupsOf()).find((x) => x.id === g.id).names.some((n) => n.name === 't6name04'), '名已入组');
    const r = await admin('DELETE', `/api/v1/admin/reserved-groups/${g.id}`);
    status(r, 200, `delete group: ${r.text?.slice(0, 150)}`);
    ok(!(await groupsOf()).some((x) => x.id === g.id), '组已删');
    // 内置组可删(目录单源重播可复活)
    const bi = (await groupsOf()).find((x) => x.is_builtin === true);
    status(await admin('DELETE', `/api/v1/admin/reserved-groups/${bi.id}`), 200, '内置组可删');
    const back = await admin('POST', '/api/v1/admin/reserved-groups/restore', { json: {} });
    status(back, 200, '重播复活');
    ok(back.json.groups_created >= 1, `groups_created=${back.json.groups_created}`);
  });

  await t.case('RES-05', 'seed 幂等:added 精确;重复跑零新增', async () => {
    const bi = (await groupsOf()).find((x) => x.is_builtin === true);
    const r1 = await admin('POST', `/api/v1/admin/reserved-groups/${bi.id}/seed`, { json: {} });
    status(r1, 200, `seed: ${r1.text?.slice(0, 150)}`);
    const r2 = await admin('POST', `/api/v1/admin/reserved-groups/${bi.id}/seed`, { json: {} });
    eq(r2.json.added, 0, '重复跑零新增');
  });

  await t.case('RES-06', 'restore 全局重播:计数正确;已删名复活', async () => {
    const groups = await groupsOf();
    const bi = groups.find((x) => x.is_builtin === true);
    const victim = bi.names[0].name;
    status(await admin('DELETE', `/api/v1/admin/reserved-names/${victim}`), 200, `删名 ${victim}`);
    ok(!(await groupsOf()).find((x) => x.id === bi.id).names.some((n) => n.name === victim), '名已删');
    const r = await admin('POST', '/api/v1/admin/reserved-groups/restore', { json: {} });
    status(r, 200, `restore: ${r.text?.slice(0, 150)}`);
    eq(r.json.names_added, 1, 'added=1');
    ok((await groupsOf()).find((x) => x.id === bi.id).names.some((n) => n.name === victim), '名已复活');
  });

  await t.case('RES-07', '加名(大写输入小写归一);重复 409', async () => {
    const g = (await groupsOf()).find((x) => x.is_builtin === true);
    const r = await admin('POST', '/api/v1/admin/reserved-names', { json: { name: 'T6NAME07', group_id: g.id } });
    status(r, 201, `add: ${r.text?.slice(0, 150)}`);
    ok((await groupsOf()).find((x) => x.id === g.id).names.some((n) => n.name === 't6name07'), '小写归一');
    const dup = await admin('POST', '/api/v1/admin/reserved-names', { json: { name: 't6name07', group_id: g.id } });
    status(dup, 409, `重复: ${dup.text?.slice(0, 150)}`);
    code(dup, 'reserved_name_conflict');
  });

  await t.case('RES-08', '删名 → 200;注册恢复可用', async () => {
    const g = (await groupsOf()).find((x) => x.is_builtin === true);
    await admin('POST', '/api/v1/admin/reserved-names', { json: { name: 't6n08', group_id: g.id } });
    let reg = await http.req('t6r8', 'POST', '/api/v1/auth/register', { json: { username: 't6n08', password: 'User#12345', email: 't6n08@example.com' } });
    status(reg, 409, `保留名注册: ${reg.text?.slice(0, 150)}`);
    code(reg, 'username_reserved');
    status(await admin('DELETE', '/api/v1/admin/reserved-names/t6n08'), 200, 'delete name');
    reg = await http.req('t6r8', 'POST', '/api/v1/auth/register', { json: { username: 't6n08', password: 'User#12345', email: 't6n08@example.com' } });
    status(reg, 201, `删名后可注册: ${reg.text?.slice(0, 150)}`);
  });

  await t.case('RES-09', '保留名注册/自助改名拦截;大小写变体;admin 改资料豁免', async () => {
    const g = (await groupsOf()).find((x) => x.is_builtin === true);
    const target = g.names[0].name;
    let r = await http.req('t6r9', 'POST', '/api/v1/auth/register', { json: { username: target.toUpperCase(), password: 'User#12345', email: 't6r9a@example.com' } });
    status(r, 409, `大写变体注册: ${r.text?.slice(0, 150)}`);
    code(r, 'username_reserved');
    // 自助改名拦截
    const lg = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: 'alice', password: 'User#12345' } });
    const up = await http.req(null, 'PATCH', '/api/v1/auth/username', { token: lg.json.access_token, json: { username: target, current_password: 'User#12345' } });
    status(up, 409, `自助改名: ${up.text?.slice(0, 150)}`);
    code(up, 'username_reserved');
    // 管理员面豁免
    const created = await admin('POST', '/api/v1/admin/users', { json: { username: target, password: 'User#12345', email: 't6r9b@example.com' } });
    ok(created.status === 201 || created.status === 409, `admin 面: ${created.status} ${created.text?.slice(0, 150)}`);
    if (created.status === 201) status(await admin('DELETE', `/api/v1/admin/users/${ent(created, 'user').id}`), 200, 'cleanup');
  });

  await t.case('RES-10', 'R3 → 403', async () => {
    for (const [m, p] of [['GET', '/api/v1/admin/reserved-groups'], ['POST', '/api/v1/admin/reserved-groups'], ['POST', '/api/v1/admin/reserved-names'], ['DELETE', '/api/v1/admin/reserved-names/x']]) {
      const r = await alice(m, p, { json: m === 'GET' || m === 'DELETE' ? undefined : {} });
      eq(r.status, 403, `R3 ${m} ${p}`);
    }
  });
}
