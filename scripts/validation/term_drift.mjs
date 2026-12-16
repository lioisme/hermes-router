#!/usr/bin/env node
/**
 * FRANCIUM_V1 D4(第八十六次业主令④):五语术语漂移门禁。
 *
 * 现有 `banned_words.mjs` 只查 TERMS §22 的禁用词,`i18n.spec.ts` 只查键/占位符/
 * 照抄;两者都不管「同一概念在各语/各键用两个词」。本件补这一层:
 *  ① 凭据域(credential)五语各一词面,zh 禁「凭证」(打款凭证 = 付款单据,不在域内);
 *  ② `memo` = 说明、`note` = 备注(流水与审批两个域不得互换);
 *  ③ 实例三面导航键分名(管理「平台实例」/ 用户「实例目录」),不得一名两用;
 *  ④ 术语闭集里不得回潮退役词(接入凭据 / 上游 Key)。
 *
 * 负控:`--self-test` 用合成词典跑同一检查器,每类违规都必须被检出。
 *
 * 用法:node scripts/validation/term_drift.mjs [REPO_ROOT] [--self-test]
 */
import fs from 'node:fs'
import path from 'node:path'
import vm from 'node:vm'
import { localeNames } from '../lib/locales.mjs'

const ROOT = process.argv[2] && !process.argv[2].startsWith('--') ? process.argv[2] : '.'
const SELF_TEST = process.argv.includes('--self-test')
const LANGS = localeNames(ROOT)

/** 词典 = 纯对象字面量;剥 `export default` 与尾部 `as const` 后按 JS 执行。 */
function loadDict(lang, root = ROOT) {
  const file = path.join(root, 'webui/src/locales', `${lang}.ts`)
  const src = fs.readFileSync(file, 'utf8')
    .replace(/^export default /, 'module.exports = ')
    .replace(/\s+as const\s*$/, '\n')
  const sandbox = { module: { exports: {} } }
  vm.runInNewContext(src, sandbox, { filename: file })
  return sandbox.module.exports
}

function flat(obj, prefix = '', out = {}) {
  for (const [k, v] of Object.entries(obj)) {
    const p = prefix ? `${prefix}.${k}` : k
    if (typeof v === 'string') out[p] = v
    else if (v && typeof v === 'object') flat(v, p, out)
  }
  return out
}

const CREDENTIAL_KEY = /(credential|myCredentials|credentialsTitle|credentialDetail|providerCredentials)/i
const RETIRED = ['接入凭据', '上游 Key', '凭据']

/** 返回 [{rule, key, message}]。纯函数 ⇒ 正向与 --self-test 共用。 */
export function check(dicts) {
  const flatDicts = Object.fromEntries(LANGS.map(l => [l, flat(dicts[l])]))
  const zh = flatDicts.zh
  const out = []
  for (const [key, value] of Object.entries(zh)) {
    // THORIUM_V1 D8(R-3,第八十九次业主令⑧)改判:统一词典为「凭证」⇒
    // 凭据域 zh 禁「凭据」(反向;RADIUM 旧判「禁凭证」随批退役,历史留痕见 TERMS THORIUM 段)
    if (CREDENTIAL_KEY.test(key) && value.includes('凭据')) {
      out.push({ rule: 'credential-term', key, message: `zh 凭证域仍用「凭据」: ${key} = ${value}` })
    }
    for (const word of RETIRED) {
      if (value.includes(word)) {
        out.push({ rule: 'retired-term', key, message: `zh 退役词回潮「${word}」: ${key} = ${value}` })
      }
    }
  }
  const memo = zh['aurum.wallet.colMemo']
  if (memo !== '说明') out.push({ rule: 'memo-domain', key: 'aurum.wallet.colMemo', message: `流水说明应为「说明」,实为「${memo}」` })
  // URANIUM_V1 D3(第九十一次业主令③):「我的提现」清单退役 ⇒ 驳回原因列词条
  // `wallet.colWithdrawalNote` 随列清除;note-domain 词面规则同批退役(驳回原因/打款
  // 凭证改住流水说明列,词面由 memo-domain 单源承载)。
  for (const lang of ['en', 'ja', 'ko', 'pt']) {
    const v = flatDicts[lang]?.['aurum.wallet.colMemo']
    const want = { en: 'Description', ja: '説明', ko: '설명', pt: 'Descrição' }[lang]
    if (v !== want) out.push({ rule: 'memo-domain', key: `${lang}.aurum.wallet.colMemo`, message: `应为「${want}」,实为「${v}」` })
  }
  // RADIUM_V1 D2：管理「提供商」/ 用户「凭据」两面分名；旧「实例」词面退役。
  const adminNav = zh['nav.providers']
  const userNav = zh['nav.credentials']
  if (!adminNav || !userNav || adminNav === userNav) {
    out.push({ rule: 'nav-split', key: 'nav.providers|nav.credentials', message: `提供商/凭据导航须分名:管理「${adminNav}」/ 用户「${userNav}」` })
  }
  for (const [key, value] of Object.entries(zh)) {
    const providerDomain = key.startsWith('provider.') || key.startsWith('nav.providers') || key.startsWith('nav.adminUpstreamModels') || key.startsWith('nav.credentials') || key.includes('instance_')
    if (!providerDomain) continue
    for (const word of ['平台实例', '实例模型', '实例凭据', '实例目录']) {
      if (value.includes(word)) out.push({ rule: 'retired-provider-term', key, message: `提供商域退役词回潮「${word}」: ${key} = ${value}` })
    }
  }
  // 2026-12-12 业主令⑧:同一事物只许一个名。提供商实体不得再出现同义词。
  for (const [key, value] of Object.entries(zh)) {
    for (const word of ['供应商', '服务商', '支付通道', '支付渠道', '收款通道', '上游通道']) {
      if (value.includes(word)) out.push({ rule: 'provider-synonym', key, message: `${key} 仍用同义词「${word}」: ${value}` })
    }
  }
  // T4(2026-12-15 令④):营销对象词面 —— 投放/奖励项/门槛 不再作为对象名;
  // 兑换码为 gift code 的规范显示名(礼品码退役)。
  const MARKETING_KEY = /^(marketing\.|rewards\.|errCodes\.reward_|errCodes\.redeem_)/
  for (const [key, value] of Object.entries(zh)) {
    for (const word of ['礼品码']) {
      if (value.includes(word)) out.push({ rule: 'gift-code-term', key, message: `${key} 仍用「${word}」(规范 = 兑换码): ${value}` })
    }
    if (!MARKETING_KEY.test(key)) continue
    for (const word of ['投放', '奖励项', '门槛']) {
      if (value.includes(word)) out.push({ rule: 'marketing-object-term', key, message: `${key} 仍用退役对象名「${word}」: ${value}` })
    }
  }
  // T4:提供商域不得用「厂商」(模型厂商 = 另一个对象,经键名豁免)。
  const MODEL_VENDOR_KEY = /(modelVendor|ModelVendor|filterVendor|VendorRule|vendorRule|vendor_rule|model_vendor)/i
  for (const [key, value] of Object.entries(zh)) {
    if (!(key.startsWith('provider.') || key.startsWith('errCodes.'))) continue
    if (MODEL_VENDOR_KEY.test(key)) continue
    if (value.includes('厂商')) out.push({ rule: 'provider-vendor-synonym', key, message: `${key} 以「厂商」指提供商: ${value}` })
  }
  // T4:用户面 provider_instance 显示名 = 提供商;「提供商实例」「实例 ID」退役。
  for (const [key, value] of Object.entries(zh)) {
    for (const word of ['提供商实例', '实例 ID']) {
      if (value.includes(word)) out.push({ rule: 'provider-instance-term', key, message: `${key} 仍用「${word}」: ${value}` })
    }
  }
  // 上游凭证五语同词:除 methodApiKey(认证方式名)外不得称 API key/APIキー/API 키。
  const credentialBanned = {
    zh: /API Key/,
    en: /\bAPI key\b/i,
    ja: /APIキー/,
    ko: /API\s*키/,
    pt: /\bchave de API\b/i,
  }
  for (const [lang, dict] of Object.entries(flatDicts)) {
    for (const [key, value] of Object.entries(dict)) {
      if (!CREDENTIAL_KEY.test(key) || key.endsWith('.methodApiKey')) continue
      if (credentialBanned[lang]?.test(value)) {
        out.push({ rule: 'credential-upstream-key', key, message: `${lang} 上游凭证不得称 API key: ${key} = ${value}` })
      }
    }
  }
  // 支付 provider:五语各一词面;不得再出现 channel/通道/渠道/채널/チャネル/canal。
  const paymentBanned = {
    zh: /通道|渠道/,
    en: /channel/i,
    ja: /チャネル/,
    ko: /채널/,
    pt: /canal|Canal|canais|Canais/,
  }
  for (const [lang, dict] of Object.entries(flatDicts)) {
    for (const [key, value] of Object.entries(dict)) {
      if (!(key.startsWith('payment.') || key.includes('payment_'))) continue
      if (paymentBanned[lang]?.test(value)) {
        out.push({ rule: 'payment-provider-term', key, message: `${lang} 支付域仍用通道词面: ${key} = ${value}` })
      }
    }
  }
  return out
}

const T0 = {
  zh: {
    wallet: { colMemo: '说明', colWithdrawalNote: '打款凭证 / 备注' },
    nav: { providers: '提供商', credentials: '凭据' },
    provider: { credentialDetail: '凭据详情' },
  },
  en: { aurum: { wallet: { colMemo: 'Description' } } },
  ja: { aurum: { wallet: { colMemo: '説明' } } },
  ko: { aurum: { wallet: { colMemo: '설명' } } },
  pt: { aurum: { wallet: { colMemo: 'Descrição' } } },
}

function selfTest() {
  const failures = []
  const expectRule = (name, dicts, rule) => {
    const hit = check(dicts).some(f => f.rule === rule)
    if (!hit) failures.push(`负控未检出: ${name} (${rule})`)
  }
  // THORIUM D8 反向负控:凭证域写「凭据」即红(旧「写凭证即红」判例随 R-3 退役)
  expectRule('凭证写成凭据', { ...T0, zh: { ...T0.zh, provider: { credentialDetail: '凭据详情' } } }, 'credential-term')
  expectRule('memo 写成备注', { ...T0, zh: { ...T0.zh, wallet: { colMemo: '备注', colWithdrawalNote: '打款凭证 / 备注' } } }, 'memo-domain')
  expectRule('导航一名两用', { ...T0, zh: { ...T0.zh, nav: { providers: '提供商', credentials: '提供商' } } }, 'nav-split')
  expectRule('退役词回潮', { ...T0, zh: { ...T0.zh, foo: { bar: '接入凭据' } } }, 'retired-term')
  expectRule('退役词回潮(凭据)', { ...T0, zh: { ...T0.zh, foo: { bar: '用户凭据' } } }, 'retired-term')
  expectRule('提供商域旧词回潮', { ...T0, zh: { ...T0.zh, provider: { title: '平台实例' } } }, 'retired-provider-term')
  expectRule('提供商同义词', { ...T0, zh: { ...T0.zh, foo: { bar: '供应商' } } }, 'provider-synonym')
  expectRule('营销对象退役词', { ...T0, zh: { ...T0.zh, marketing: { title: '限时投放' } } }, 'marketing-object-term')
  expectRule('兑换码写成礼品码', { ...T0, zh: { ...T0.zh, rewards: { title: '礼品码' } } }, 'gift-code-term')
  expectRule('提供商称厂商', { ...T0, zh: { ...T0.zh, errCodes: { vendor_required: '缺少厂商' } } }, 'provider-vendor-synonym')
  expectRule('提供商实例词面', { ...T0, zh: { ...T0.zh, provider: { instanceId: '实例 ID' } } }, 'provider-instance-term')
  expectRule('上游凭证称 API Key', { ...T0, zh: { ...T0.zh, errCredentialNotSet: '尚未配置 API Key' } }, 'credential-upstream-key')
  expectRule('支付域称通道', { ...T0, zh: { ...T0.zh, payment: { providerLabel: '支付通道' } } }, 'payment-provider-term')
  if (failures.length) {
    for (const f of failures) console.error(`FAIL ${f}`)
    process.exit(1)
  }
  console.log('term_drift self-test PASS')
}

if (SELF_TEST) {
  selfTest()
} else {
  const dicts = Object.fromEntries(LANGS.map(l => [l, loadDict(l)]))
  const problems = check(dicts)
  // 2026-12-12 业主令⑧:源码/公开文档中的「供应商」也清零(历史私有台账除外)。
  const walk = (dir, exts, out) => {
    if (!fs.existsSync(dir)) return
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, e.name)
      if (e.isDirectory()) {
        if (e.name === 'private' || e.name === 'node_modules' || e.name === 'target') continue
        walk(full, exts, out)
      } else if (exts.some(x => e.name.endsWith(x))) {
        out.push(full)
      }
    }
  }
  const sources = []
  walk(path.join(ROOT, 'rust'), ['.rs'], sources)
  walk(path.join(ROOT, 'docs'), ['.md'], sources)
  const readme = path.join(ROOT, 'README.zh-CN.md')
  if (fs.existsSync(readme)) sources.push(readme)
  for (const file of sources) {
    // 术语表本身必须列出退役词(负控词典),是唯一豁免面。
    if (file.endsWith(path.join('docs', 'TERMS.md'))) continue
    const text = fs.readFileSync(file, 'utf8')
    if (text.includes('供应商')) {
      problems.push({ rule: 'provider-synonym-source', key: path.relative(ROOT, file), message: `源码/公开文档仍用「供应商」: ${path.relative(ROOT, file)}` })
    }
  }
  if (problems.length) {
    for (const p of problems.slice(0, 40)) console.error(`FAIL [${p.rule}] ${p.message}`)
    if (problems.length > 40) console.error(`… 另有 ${problems.length - 40} 条`)
    process.exit(1)
  }
  console.log('term_drift PASS (credential / memo / nav / provider / payment / retired-term)')
}
