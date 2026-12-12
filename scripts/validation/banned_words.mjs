#!/usr/bin/env node
/**
 * banned_words.mjs — FERRUM_V1 D10 展示面禁用词机检（AC-33;INV-FR-09）。
 *
 * 权威词源 = `docs/TERMS.md` §22 FERRUM_V1 词表。被测面 = 五语词典
 * `webui/src/locales/{zh,en,ja,ko,pt}.ts` 的**显示值**（引号内字符串;注释剥除,
 * 键名不在值域内）。不测代码注释/审计台账 —— 「生产者」等词在那些面合法。
 *
 * 判据（全部可机判）:
 *   ① 采集自证:每语显示值枚数 ≥ MIN_STRINGS（防解析器空转变绿）;
 *   ② 禁用词在对应语种显示值零命中;命中即指名「文件:行 词 → 值」;
 *   ③ `--selftest`:对临时夹具注入一词必红、干净夹具必绿（负控;由
 *      `scripts/validation/tests/ferrum_gates.test.mjs` 驱动）。
 *
 * 用法:node scripts/validation/banned_words.mjs [root]
 * 退出码:0 = 全绿 / 1 = 有命中或采集失效。
 */
import fs from 'node:fs'
import path from 'node:path'
import os from 'node:os'
import { fileURLToPath } from 'node:url'
import { localeNames } from '../lib/locales.mjs'

const argv = process.argv.slice(2)
const selftest = argv.includes('--selftest')
const positional = argv.filter(a => !a.startsWith('--'))
// 缺省根 = 脚本所在仓根(宪法臂以任意 cwd 调起也稳定);显式传参覆盖(测试夹具)。
const ROOT = positional[0] ?? path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')

const LOCALES = localeNames(ROOT)
/** 每语禁用词（权威 = TERMS §22;仅列**展示值**面,含大小写敏感原样匹配）。
 *  en 列表刻意不含 Inbound/Outbound:网络语境（出站代理 / 入站通知台账）为合法用词;
 *  方向轴改判由 en 词典按目标词（Consumed/Produced）承担,五语键对等臂覆盖。 */
const BANNED = {
  zh: [
    '改名', // THORIUM D8(令⑨):rename = 重命名(TERMS §3 THORIUM 行)
    '调入', '调出', '虚拟模型', '生产者', '生产者中心',
    '发布为平台模型', '订阅', '订阅计划', '套餐',
    // RPM/TPM 已移出：2026-12-11 业主明确要求看板新增「平均 RPM / 平均 TPM」；
    // 旧禁用针对已退役的套餐分钟级限流词面，指标名不再属于该禁用域。
    '待结算', '可结算', '并发上限', '额度窗口',
  ],
  en: ['Virtual model', 'Producer center'],
  ja: ['バーチャルモデル', 'プロデューサーセンター'],
  ko: ['가상 모델', '프로듀서 센터'],
  pt: ['Modelo virtual', 'Central do produtor'],
}
const MIN_STRINGS = 200

/** 状态机扫描:剥除注释,收集双/单引号字符串(含转义处理)。 */
function collectStrings(src) {
  const out = []
  let i = 0
  let line = 1
  while (i < src.length) {
    const c = src[i]
    if (c === '\n') { line += 1; i += 1; continue }
    if (c === '/' && src[i + 1] === '/') {
      while (i < src.length && src[i] !== '\n') i += 1
      continue
    }
    if (c === '/' && src[i + 1] === '*') {
      i += 2
      while (i < src.length && !(src[i] === '*' && src[i + 1] === '/')) {
        if (src[i] === '\n') line += 1
        i += 1
      }
      i += 2
      continue
    }
    if (c === '"' || c === "'" || c === '`') {
      const quote = c
      const startLine = line
      let buf = ''
      i += 1
      while (i < src.length && src[i] !== quote) {
        if (src[i] === '\\') { buf += src[i + 1] ?? ''; i += 2; continue }
        if (src[i] === '\n') {
          // 跨行模板串:按行续接,保持行号可归因
          if (quote !== '`') break
          line += 1
        }
        buf += src[i]
        i += 1
      }
      i += 1
      out.push({ text: buf, line: startLine })
      continue
    }
    i += 1
  }
  return out
}

function scanLocale(locale, src) {
  const strings = collectStrings(src)
  const hits = []
  for (const s of strings) {
    for (const w of BANNED[locale] ?? []) {
      if (s.text.includes(w)) {
        hits.push({ line: s.line, word: w, value: s.text.slice(0, 80) })
      }
    }
  }
  return { count: strings.length, hits }
}

if (selftest) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'banned-words-'))
  try {
    // ① 干净夹具:全绿
    const clean = 'export default { a: \'消费模型\', b: \'生产模型\' }'
    // ② 注入一词:必红
    const dirty = 'export default { a: \'调出收入\' }'
    const c = scanLocale('zh', clean)
    const d = scanLocale('zh', dirty)
    const okClean = c.hits.length === 0
    const okDirty = d.hits.length === 1 && d.hits[0].word === '调出'
    // ③ 注释不误伤:注释里的禁用词不得命中
    const commented = '// 调出旧词:改判为生产\nconst x = \'生产模型\''
    const okComment = scanLocale('zh', commented).hits.length === 0
    if (!okClean || !okDirty || !okComment) {
      console.error(`[banned-words] SELFTEST FAIL clean=${okClean} dirty=${okDirty} comment=${okComment}`)
      process.exit(1)
    }
    console.log('[banned-words] SELFTEST PASS(干净绿 / 注入红 / 注释不误伤)')
    process.exit(0)
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true })
  }
}

let fail = 0
let grandTotal = 0
for (const locale of LOCALES) {
  const rel = `webui/src/locales/${locale}.ts`
  const p = path.join(ROOT, rel)
  if (!fs.existsSync(p)) {
    console.error(`FAIL  禁用词臂:缺文件 ${rel}`)
    fail += 1
    continue
  }
  const { count, hits } = scanLocale(locale, fs.readFileSync(p, 'utf8'))
  grandTotal += count
  if (count < MIN_STRINGS) {
    console.error(`FAIL  禁用词臂:${rel} 显示值仅 ${count} 枚(<${MIN_STRINGS} = 解析器空转)`)
    fail += 1
    continue
  }
  for (const h of hits) {
    console.error(`FAIL  禁用词臂:${rel}:${h.line} 「${h.word}」→ ${h.value}`)
    fail += 1
  }
}
if (grandTotal < MIN_STRINGS * LOCALES.length) {
  console.error(`FAIL  禁用词臂:五语合计显示值 ${grandTotal} 枚(<${MIN_STRINGS * LOCALES.length} = 采集失效)`)
  fail += 1
}
if (fail === 0) {
  console.log(`PASS  禁用词臂:五语显示值 ${grandTotal} 枚 · TERMS §22 禁用词零命中`)
} else {
  console.error(`[banned-words] ${fail} 处问题`)
}
process.exit(fail === 0 ? 0 : 1)
