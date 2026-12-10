//! lib/isolation.mjs — 跨任务隔离(G6 单轮一次性门禁的支撑件)。
//!
//! 动机(实测暴露的真实耦合):
//! * 任务内的破坏性操作(revoke-sessions / 改密 / 停用)会 bump `token_version`,
//!   使 `S.*.token` 对后续任务失效(T0 X-03 曾直接打掉 bob 的会话 → T1/T2/T5
//!   全线 401 session_revoked)。
//!
//! FERRUM_V1:计划/订阅/额度窗/限流整体物理退役 —— 原「计划 A 窗口恢复」与
//! 「推理任务前放宽窗口」两个动作失去对象,本模块只剩**令牌重取**一项。
//!
//! 纪律:每个任务边界调用 [`refreshIsolation`] 重取角色令牌。
//! 失败仅告警不中断(改密类任务可能已使某角色口令失效,由该任务自行收口)。

const ROLES = [
  ['admin', 'valadm', 'Admin#12345'],
  ['manager', 'valmgr', 'User#12345'],
  ['alice', 'alice', 'User#12345'],
  ['bob', 'bobby', 'User#12345'],
  ['carol', 'carol', 'User#12345'],
];

/** 任务边界复位:重取角色令牌(失败仅告警)。 */
export async function refreshIsolation(ctx) {
  const { http, seed: S } = ctx;
  for (const [key, username, password] of ROLES) {
    const r = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username, password } });
    if (r.status !== 200) {
      console.warn(`[isolation] refresh ${key} failed: ${r.status} ${(r.text || '').slice(0, 120)}`);
      continue;
    }
    // 契约差异:`S.admin` 为**裸令牌字符串**,其余角色为 `{ id, username, token }`
    // 对象(与 lib/seed.mjs 单源);按形态分别回写,避免把 S.admin 覆写成对象。
    if (typeof S[key] === 'string' || S[key] === undefined) S[key] = r.json.access_token;
    else S[key].token = r.json.access_token;
  }
}
