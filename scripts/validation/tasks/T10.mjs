//! T10 — 四协议 HTTP 矩阵补档(PHOSPHORUS_V1):Gemini 入口 + 方言信封 + 音频模态。
//! T3 已覆盖 chat/responses/messages/images;本档补 Gemini 入口经 canonical 转换
//! 的原生路由、流式终帧、Google RPC 错误信封与音频输入承载。
//! 判据 = 每例明确预期;不允许传输层错误;计费/落账只在断言需要的用例覆盖。

import { ok, eq, status, sleep } from '../lib/util.mjs';

export const meta = { id: 'T10', title: '四协议矩阵(Gemini 入口与方言信封)' };

const OPENAI_ONLY = ['openai-completions'];

export async function run(ctx) {
  const { http, base, mockBase, seed: S, t } = ctx;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });

  // 转换总闸开:入口 Gemini ∉ 上游有效集(仅 openai-completions)时走 canonical。
  status(
    await admin('PATCH', '/api/v1/admin/settings', { json: { protocol_conversion_enabled: true } }),
    200,
    'enable protocol conversion',
  );

  const mkChain = async (name, anchor) => {
    const ir = await admin('POST', '/api/v1/admin/provider-instances', {
      json: {
        display_name: 't10-' + name,
        driver_name: 'custom',
        protocols: OPENAI_ONLY,
        base_url: mockBase,
      },
    });
    status(ir, 201, `instance ${name}: ${ir.text?.slice(0, 150)}`);
    const pi = ir.json.provider_instance;
    status(
      await admin('POST', `/api/v1/provider-instances/${pi.id}/credentials`, {
        json: { api_key: 'k-' + name, label: 't10' },
      }),
      201,
      `credential ${name}`,
    );
    const pr = await admin('POST', `/api/v1/admin/provider-instances/${pi.id}/models`, {
      json: { vendor_model_id: anchor },
    });
    status(pr, 201, `pm ${name}`);
    const pm = pr.json.instance_model ?? pr.json.physical_model ?? pr.json;
    const vr = await admin('POST', '/api/v1/admin/virtual-models', {
      json: { name: 'vm-t10-' + name, input_price: 10, output_price: 30, cache_price: 0 },
    });
    status(vr, 201, `vm ${name}`);
    const vm = vr.json.virtual_model ?? vr.json;
    status(
      await admin('POST', `/api/v1/admin/virtual-models/${vm.id}/routes`, {
        json: { physical_model_uid: pm.id },
      }),
      201,
      `route ${name}`,
    );
    return vm.name;
  };

  const geminiPost = async (path, key, body, stream = false) => {
    const res = await fetch(base + path, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-goog-api-key': key },
      body: JSON.stringify(body),
    });
    const text = await res.text();
    return { status: res.status, text, json: (() => { try { return JSON.parse(text); } catch { return null; } })() };
  };

  const name = await mkChain('gem', 'mock-chat');
  const key = S.alice.token;

  await t.case('T10-G1', 'Gemini 非流式入口经 canonical 转换(text+audio 不丢)', async () => {
    const r = await geminiPost(`/v1beta/models/${name}:generateContent`, key, {
      contents: [{ role: 'user', parts: [
        { text: 'hello t10' },
        { inlineData: { mimeType: 'audio/wav', data: 'QUJD' } },
      ] }],
      generationConfig: { maxOutputTokens: 32 },
    });
    status(r, 200, `gemini: ${r.text.slice(0, 160)}`);
    eq(r.json.modelVersion, name, '回程模型标识 = 平台模型名');
    ok(r.json.candidates?.[0]?.content?.parts?.some((p) => typeof p.text === 'string' && p.text.length > 0), 'parts[].text 非空');
    ok(!r.json.choices && !r.json.object, 'OpenAI 形不得混入 Gemini 回程');
    const seen = await (await fetch(mockBase + '/__last')).json();
    const raw = String(JSON.stringify(seen.body ?? seen));
    // egress 是 openai-completions ⇒ 音频以 canonical input_audio 承载;
    // 若未来该腿改走 Gemini 原生,则期待 inlineData。两者任一都算承载。
    ok(raw.includes('input_audio') || raw.includes('inlineData') || raw.includes('audio/wav'),
      `上游必须收到音频部件: ${JSON.stringify(seen).slice(0, 200)}`);
  });

  await t.case('T10-G2', 'Gemini 流式入口帧与终态(无 [DONE] 泄漏)', async () => {
    const res = await fetch(base + `/v1beta/models/${name}:streamGenerateContent?alt=sse`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-goog-api-key': key },
      body: JSON.stringify({ contents: [{ role: 'user', parts: [{ text: 'stream t10' }] }] }),
    });
    status(res, 200, 'gemini stream');
    const text = await res.text();
    ok(text.includes('candidates') || text.includes('text'), `流帧承载文本: ${text.slice(-120)}`);
    ok(!text.includes('data: [DONE]'), 'canonical [DONE] 不得泄漏进 Gemini 流');
    ok(!text.includes('"error"'), `上游错误不得混入正常流: ${text.slice(-120)}`);
  });

  await t.case('T10-G3', 'Gemini 未知模型 = Google RPC 方言信封', async () => {
    const res = await fetch(base + '/v1beta/models/no-such-t10:generateContent', {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-goog-api-key': key },
      body: JSON.stringify({ contents: [{ role: 'user', parts: [{ text: 'hi' }] }] }),
    });
    eq(res.status, 404, `status ${res.status}`);
    const j = await res.json();
    eq(j.error?.code, 404, 'error.code = http 状态');
    eq(j.error?.status, 'NOT_FOUND', 'Google status 名');
    eq(j.error?.details?.[0]?.reason, 'model_not_found', '稳定码入 details.reason');
    ok(!j.type && !j.error?.type, 'OpenAI/Anthropic 形不得混入');
  });

  // 复位:本轮临时库用后即弃,无需恢复;留一条读数便于审计对账。
  await sleep(200);
}
