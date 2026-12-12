#!/usr/bin/env node
/**
 * copy_discipline.mjs — 文案纪律门禁(UNHEXBIUM_V1 W4 建;WO-165 令⑪ 收紧)。
 *
 * 为什么存在:DESIGN 早已禁解释性文本(V250 / RHODIUM D13),但无长度与词表判据 ⇒
 * 存量提示键混着机制旁白与整段卡面说明。本件把「不解释机制 + 说明文字有界 +
 * 禁常驻提示/解释段落」做成静态判据(扫描面 = 五语词典 `webui/src/locales/*.ts`
 * 的**显示值**)。
 *
 * 判据(任一命中 = 红):
 *   CD-01 机制旁白禁用词零命中(五语;仅判 `*Hint`/`*Desc`/`*Description`/`*Note`
 *         键 —— 状态吐司/标题等非解释位不在判据面)。
 *   CD-02 `*Desc` / `*Description` 值 ≤ 28 字(zh 源;卡面/弹层不得再整段解释)。
 *   CD-03 `*Hint` 值 ≤ 80 字(zh 源;WO-165 后 Hint 键整体退役,本判据保留为负控)。
 *   CD-04 采集自证:五语显示值合计 ≥ 2000 且每语 ≥ 400。
 *   CD-05 `*Hint` / `*Help` / `*Tip` / `*Note` 键零容忍(WO-165 令⑪:常驻提示/说明
 *         段落删除或改自明控件;功能性模板变量/语法参考改名 `*Reference` 后豁免)。
 *   CD-06 zh 值含 `。` / `；` 的非允许面必红(允许面 = 副标题/简介/说明/警告/错误/
 *         空态事实/确认/正文/消息/占位/示例/单位);错误码/校验/无障碍描述按路径豁免。
 *
 * 用法：`node scripts/validation/copy_discipline.mjs [repoRoot]`
 * 负控：`node --test scripts/validation/tests/copy_discipline.test.mjs`
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { localeNames } from '../lib/locales.mjs'

const DEFAULT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const LANGS = localeNames(DEFAULT_ROOT)

/** CD-01 机制旁白词表(跨语种以中文词面为主;en 侧同样列出对应短语)。 */
const MECH = [
  '加密入库', '加密存储', '审计留痕', '留审计痕',
  /已停用.{0,12}请联系/, /如需.{0,8}请联系/,
  '重启后生效', '不参与请求准入', '热重建', '即插即用',
  /stored encrypted/i, /audit trail/i, /takes effect after (a )?restart/i,
]

/** 提取词典源里的顶层字符串键值对(对象字面量文本级;值 = 单行字符串)。 */
export function parseDict(src) {
  const out = []
  for (const m of src.matchAll(/^\s*([A-Za-z0-9_]+):\s*(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)')\s*,?\s*$/gm)) {
    out.push({ key: m[1], value: m[2] ?? m[3] ?? '' })
  }
  return out
}

/** 嵌套路径解析(复用 2 空格缩进词典结构;叶子值 = 单行字符串)。 */
export function parseTree(src) {
  const out = []
  const stack = []
  for (const line of src.split(/\r?\n/)) {
    const open = line.match(/^\s*([A-Za-z0-9_]+):\s*\{\s*$/)
    if (open) {
      stack.push(open[1])
      continue
    }
    if (/^\s*\},?\s*$/.test(line)) {
      stack.pop()
      continue
    }
    const leaf = line.match(/^\s*([A-Za-z0-9_]+):\s*(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)')\s*,?\s*$/)
    if (leaf && stack.length) {
      out.push({
        key: leaf[1],
        path: [...stack, leaf[1]].join('.'),
        value: leaf[2] ?? leaf[3] ?? '',
      })
    }
  }
  return out
}

const isReference = (v) => /\{[A-Za-z_]/.test(v) || /:[<A-Za-z]/.test(v)

const SENTENCE_ALLOWED = /(Subtitle|Intro|Description|Desc|Warning|Error|Empty|Confirm|Body|Message|Placeholder|Example|Unit|Notice|Failed|TooLarge|TooMany|Required|Invalid|Missing|Conflict|Unavailable|Reached|Denied|Forbidden|Timeout|Exceeded|NotAllowed|Done|Success|Pending|Restart|Unsupported|Referenced|Reference|Limit|NotFound|Rule|Scope|Disclaimer|Disabled|Risk|Instantiated|Restored)$/i
const LEAF_ALLOWED = /^(err|empty|no[A-Z]|invalid|rotate)/i
const PATH_ALLOWED = /^(errCodes|validation|a11y|meta|seo|landing|about)\./

/** 纯函数：langs = [{lang, entries}] → failures。 */
export function checkCopy(langs) {
  const failures = []
  for (const { lang, entries } of langs) {
    for (const { key, path: entryPath, value } of entries) {
      const fullPath = entryPath ?? key
      const len = [...value].length
      const isErrCode = fullPath.startsWith('errCodes.')
      const inScope = !isErrCode && /(Hint|Desc|Description|Note|hint|desc|description|note)$/.test(key)
      if (inScope) {
        for (const pat of MECH) {
          if (typeof pat === 'string' ? value.includes(pat) : pat.test(value)) {
            failures.push(`CD-01 ${lang}:${key} 机制旁白「${String(pat)}」`)
          }
        }
      }
      if (!isErrCode && /(Hint|Help|Tip|Note|hint|help|tip|note)$/.test(key)) {
        failures.push(`CD-05 ${lang}:${fullPath} 常驻提示键退役(改自明控件或 *Reference)`)
      }
      if (lang === 'zh') {
        if (/(Desc|Description|desc|description)$/.test(key) && len > 28) {
          failures.push(`CD-02 zh:${fullPath} 说明文字 ${len} 字 > 28`)
        }
        if (/(Hint|hint)$/.test(key) && len > 80 && !isReference(value)) {
          failures.push(`CD-03 zh:${key} 提示文字 ${len} 字 > 80`)
        }
        if (
          /[。；]/.test(value)
          && !/(Hint|Help|Tip|Note|hint|help|tip|note)$/.test(key)
          && !SENTENCE_ALLOWED.test(key)
          && !LEAF_ALLOWED.test(key)
          && !PATH_ALLOWED.test(fullPath)
        ) {
          failures.push(`CD-06 zh:${fullPath} 解释性句子(含句号/分号)`)
        }
      }
    }
  }
  const self = []
  const total = langs.reduce((n, l) => n + l.entries.length, 0)
  for (const { lang, entries } of langs) {
    if (entries.length < 400) self.push(`CD-04 自证失败：${lang} 显示值仅 ${entries.length} 条(< 400)`)
  }
  if (total < 2000) self.push(`CD-04 自证失败：五语显示值合计 ${total} 条(< 2000)`)
  return [...self, ...failures]
}

export function run(root = DEFAULT_ROOT) {
  const langs = []
  for (const lang of LANGS) {
    const p = path.join(root, 'webui/src/locales', `${lang}.ts`)
    if (!fs.existsSync(p)) return [`词典缺失：${p}`]
    langs.push({ lang, entries: parseTree(fs.readFileSync(p, 'utf8')) })
  }
  return checkCopy(langs)
}

const isMain = process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href
if (isMain) {
  const root = process.argv[2] && !process.argv[2].startsWith('--') ? process.argv[2] : DEFAULT_ROOT
  const fails = run(root)
  if (fails.length) {
    for (const f of fails) console.error(`FAIL  ${f}`)
    process.exit(1)
  }
  console.log('PASS  CD-01…06 文案纪律：机制旁白零命中 / 说明有界 / 提示键退役 / 解释句零命中 / 五语采集自证')
}
