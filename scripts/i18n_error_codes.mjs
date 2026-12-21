#!/usr/bin/env node
//! STRATUM_V1 D11(业主要求⑩「完善前端多语言」)的对账器。
//!
//! 事实:后端稳定业务码是错误契约的机器可判别面(V11),前端 `ERROR_CODE_KEYS`
//! 决定「吐司上是人话还是英文码」。旧形态两轨皆失:映射表 79 条系手工维护,
//! 后端新增码静默漏配 ⇒ 用户看到「未知错误 (catalog_unsupported)」——
//! 既缺语言素材,又把机制内部码喷到界面上(违反 UI_V4 机制旁白禁令)。
//!
//! 本脚本按**码源**对账(不靠人肉数):
//!   源 = `rust/**/*.rs` 里的 `with_code("…")` 字面量
//!   表 = `webui/src/api/http.ts` 的 `ERROR_CODE_KEYS` 键集
//! 判据**单向**:码源 ⊆ 表 ⇒ 通过(每个真实发射的码都必须有人话)。
//!
//! ⚠ 「陈旧映射」一侧**不作门禁**:码也经 `ERROR_CODE_*` 常量、`ApiError` 构造器与
//! 跨 crate 引用发射(实测 `api_key_disabled`/`oauth_state_invalid` 等 27 条码在
//! `with_code("字面量")` 形态下不可见),据此删映射会吞掉活的文案(教训:
//! 把陈旧断言当产品缺陷)。本表仅按码源给出「待核实」清单。
//!
//! 用法:`node scripts/i18n_error_codes.mjs`            # 缺集非空即退出 1
//!       `node scripts/i18n_error_codes.mjs --json`      # 机器可读

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';

const repo = path.resolve(import.meta.dirname, '..');
// OGANESSON_V1 T2.4:前端已分仓 —— 词典/映射表在 hermes-web 同级检出。
const web = path.resolve(repo, '..', 'hermes-web');
const asJson = process.argv.includes('--json');
/** 扫描面下限:码源少于该数 = rg 形态失效(空转必红,教训见审计 LM-06 的 `lm6_seen<10`) */
const MIN_CODE_SOURCE = 80;

const hasGit = (() => {
  try { execFileSync('git', ['rev-parse', '--git-dir'], { cwd: repo, stdio: 'ignore' }); return true }
  catch { return false }
})();
/**
 * 码源采集。**不得硬依赖 git**:本仓在无 `.git` 的工作副本(离线导出的源码树、
 * 部分 CI 缓存卷、按目录拷贝的开发机)上同样要能跑完审计 —— 旧实现直接 `git grep`,
 * 那种环境下抛 exit 128 把门禁变成「环境有则绿、无则红」,是假信号而非缺席信号。
 * git 在场走 `git grep`(与 tracked 集一致);缺席走 `rg`(同一正则、同一作用域)。
 */
const grep = (re) => (hasGit
  ? execFileSync('git', ['grep', '-hoE', re, '--', 'rust'], {
      cwd: repo, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
    })
  : execFileSync('rg', ['-o', '--no-line-number', '-NI', re, 'rust'], {
      cwd: repo, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
    }));

/** 跨行采集(iam 的 `err(...)` 实参换行排版,行级扫描必然采不到) */
const grepMulti = (re) => execFileSync('rg', ['-o', '--no-line-number', '-NI', '-U', '--multiline-dotall', re, 'rust'], {
  cwd: repo, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
});

/**
 * 码源两形态(两形各有独占码,实测 `model_not_found` 只走 ②):
 *  ① `with_code("lit")` —— 网关侧主流形态;
 *  ② `pub const ERROR_CODE_X: &str = "lit"` —— shared 常量。
 * ⚠ 采集必须**精准优先**:泛匹配 `const *CODE*`/`Self::X => "lit"` 会把 settings 键
 * (`error_*`、`verification_code_*`)、枚举值(`weekly`/`zh`)甚至数字字面量当成码,
 * 产生 58 → 116 的假缺口(假缺口 = 门禁失去可信度,比漏判更糟)。
 * 枚举臂型码(如 http-auth `session_revoked`)由下面的显式补集登记。
 */
const CODE_PATTERNS = [
  ['with_code\\("[a-z0-9_]+"\\)', /with_code\("([a-z0-9_]+)"\)/],
  ['const +ERROR_CODE_[A-Z0-9_]*: *&str *= *"[a-z0-9_]+"', /= "([a-z0-9_]+)"/],
  // ③ PALLADIUM_V1 D11 补臂:身份域(iam)不走 `GatewayError::with_code`,而是
  //   `err(StatusCode::UNAUTHORIZED, "oauth_state_invalid", "...")` 的**位置参**构造。
  //   旧采集只有两形 ⇒ 身份域全部稳定码对门禁不可见,「缺 0」在 iam 侧是空的,
  //   而「陈旧映射」那一侧反而把在用的码列成嫌疑名单(本次审计实测:31 条陈旧里
  //   大半是 iam 在发的码)。补臂按精准形态采,不做泛匹配(泛匹配会吞 settings 键)。
  ['err\\(\\s*StatusCode::[A-Z_]+,\\s*"([a-z0-9_]+)"', /StatusCode::[A-Z_]+,\s*"([a-z0-9_]+)"/, true],
  // ④ T4(2026-12-15 令④):驱动框架 `DriverError::new("码", …)` 形态 —— 旧采集
  //   只有 with_code/常量/iam 位置参三形,Star 任务的 409/502 码因此长期漏检
  //   (`oauth_binding_reauth_required` 缺五语文案却全绿)。
  ['DriverError::new\\(\\s*"([a-z0-9_]+)"', /DriverError::new\(\s*"([a-z0-9_]+)"/, true],
];

/** ③ 形态外发射码:枚举臂/位置参构造,无法用字面量形态安全采集 ⇒ 显式登记(每条可 grep 核) */
const EXTRA_CODES = ['session_revoked'];

const codes = new Set(EXTRA_CODES);
for (const [re, pick, multi] of CODE_PATTERNS) {
  if (multi) {
    // 跨行臂:rg `-r` 直接产出捕获组(逐码一行)。`git grep` **无多行模式**,
    // 故此臂恒走 rg(审计本身已把 rg 列为前置工具,不构成新依赖)。
    const out = execFileSync('rg', [
      '-o', '--no-line-number', '-NI', '-U', '--multiline-dotall', '-r', '$1', re, 'rust',
    ], { cwd: repo, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
    for (const line of out.split('\n')) {
      const t = line.trim()
      if (/^[a-z0-9_]+$/.test(t)) codes.add(t)
    }
    continue
  }
  for (const line of grep(re).split('\n')) {
    const m = pick.exec(line);
    if (m) codes.add(m[1]);
  }
}

const http = fs.readFileSync(path.join(web, 'src/api/http.ts'), 'utf8');
const table = /const ERROR_CODE_KEYS[^=]*=\s*\{([\s\S]*?)\n\}/.exec(http)?.[1] ?? '';
const mapped = new Set([...table.matchAll(/^\s*([a-z0-9_]+):/gm)].map(m => m[1]));

// 主口径 = 词典 `errCodes` 组(`apiErrorMessage` 按 `errCodes.<码>` 直查);
// 手工 ERROR_CODE_KEYS 表仅作历史别名并入。
const zh = fs.readFileSync(path.join(web, 'src/locales/zh.ts'), 'utf8');
const dict = /errCodes: \{([\s\S]*?)\n  \}/.exec(zh)?.[1] ?? '';
for (const m of dict.matchAll(/^\s*([a-z0-9_]+):/gm)) mapped.add(m[1]);
if (!dict) {
  console.error('FAIL: 未采到词典 errCodes 组(采集形态失效,禁止以此判「零缺口」)');
  process.exit(1);
}

if (codes.size < MIN_CODE_SOURCE) {
  console.error(`FAIL: 码源扫描面仅 ${codes.size}(<${MIN_CODE_SOURCE})= 采集形态失效,禁止以此判「零缺口」`);
  process.exit(1);
}
const missing = [...codes].filter(c => !mapped.has(c)).sort();
const stale = [...mapped].filter(c => !codes.has(c)).sort();

// ── 臂④ RS-D3:知情放行码 ↔ UI 通路对账(历史任务书 D3,销 O-04)────────
// CADMIUM R9 的 409 `last_routable_leg` 后端有因、前端曾无路(只有 locales 文案 =
// 半条链)。判据三条,全在 webui/src 内机械可采,禁路径豁免:
//   ① 被守卫的写面在 api 层必须有 `force` 参数位;
//   ② 护栏文件必须**以该码为判据**且接确认交互(只放一句文案不算通路);
//   ③ 护栏必须真接线(接线面 ≥3)。
// WO-111 S10/G14 改判留痕:原钉 route/channel/physical-model 三面 —— channels.ts
// 与 physical-models.ts API 客户端整文件零消费(幽灵),随 G14 清退 ⇒ 守卫写面
// 收敛 route 面(上游模型删除);渠道/上游模型启停接线面(wired)不受影响。
// 2026-12-11 删除自由化后 `last_routable_leg` 已从码源退役(force 守卫一并删除);
// 只在码仍发射时要求前端放行通路,否则空转(陈旧映射一侧不作门禁,见文件头)。
const INFORMED_CONSENT_CODES = ['last_routable_leg'].filter(c => codes.has(c));
const legGuardFails = [];
const readIfExists = (rel) => { const p = path.join(repo, rel); return fs.existsSync(p) ? fs.readFileSync(p, 'utf8') : ''; };
/** 递归数命中文本的**文件数**(不经 shell ⇒ 无 PATH/引号噪声;调用位 = 文件含 `withLastLegForce`) */
const countHits = (relDir, needle, exts) => {
  let n = 0;
  const walk = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      if (e.name === 'node_modules' || e.name.startsWith('.')) continue;
      const p = path.join(dir, e.name);
      if (e.isDirectory()) walk(p);
      else if (exts.includes(path.extname(e.name)) && fs.readFileSync(p, 'utf8').includes(needle)) n++;
    }
  };
  const root = path.join(repo, relDir);
  if (fs.existsSync(root)) walk(root);
  return n;
};
for (const code of INFORMED_CONSENT_CODES) {
  const guarded = ['virtual-models.ts'];
  const noForce = guarded.filter(f => !/\bforce = false\b/.test(readIfExists(path.join(web, 'src/api/resources', f))));
  if (noForce.length) legGuardFails.push(`RS-D3 ${code}:api 层缺 force 参数位 → ${noForce.join(',')}`);
  // 判据读**去注释后的代码**(本仓在册:注释与被扫字面量共词 = 自触发假绿;
  // 负控实测:只改比较式、注释仍含码名时必须判红)
  const codeOnly = readIfExists(path.join(web, 'src/composables/lastLegForce.ts'))
    .replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
  if (!codeOnly.includes(code)) legGuardFails.push(`RS-D3 ${code}:护栏未以稳定码为判据(文案在 locales ≠ 通路;注释提及不算)`);
  if (!/useConfirm/.test(codeOnly)) legGuardFails.push(`RS-D3 ${code}:护栏未接确认交互`);
  const wired = countHits(path.join(web, 'src'), 'withLastLegForce', ['.vue', '.ts']);
  if (wired < 3) legGuardFails.push(`RS-D3 ${code}:接线面 ${wired} 处 <3(route/channel/physical-model 三面须齐)`);
}
if (!asJson) {
  if (legGuardFails.length === 0) {
    console.log(`[i18n-codes] PASS RS-D3 知情放行码有真通路(码 ${INFORMED_CONSENT_CODES.length} · force 位 1/1(route 面;channel/physical-model 面随 S10/G14 退役) · 接线 ${countHits(path.join(web, 'src'), 'withLastLegForce', ['.vue', '.ts'])} 处)`);
  }
  for (const f of legGuardFails) console.log(`[i18n-codes] FAIL ${f}`);
}

if (asJson) {
  console.log(JSON.stringify({ source: codes.size, mapped: mapped.size, missing, stale, legGuard: legGuardFails }, null, 2));
}
else {
  console.log(`[i18n-codes] 码源 ${codes.size} · 已映射 ${mapped.size} · 缺 ${missing.length} · 陈旧 ${stale.length}`);
  if (missing.length) console.log('  缺集:\n    ' + missing.join('\n    '));
  if (stale.length) console.log('  陈旧映射(码源零发射,须核实是否退役):\n    ' + stale.join('\n    '));
}
process.exit(missing.length > 0 || legGuardFails.length > 0 ? 1 : 0);
