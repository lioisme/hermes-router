#!/usr/bin/env node
/**
 * marketing_driver_i18n.mjs — WO-165 令②⑥:营销驱动 manifest 标签五语齐备。
 *
 * 为什么需要:驱动 `label_key` 是服务端声明的动态键,前端无法静态穷举;
 * 缺词条会在运行时显示裸键。本件把「驱动源码 label_key ⇄ 五语词典」做成静态门禁。
 *
 * 判据:
 *   MD-01 驱动源码 `label_key: "..."` 全部在 zh/en/ja/ko/pt 命中(嵌套路径解析);
 *   MD-02 标签键必须住 `marketing.driver.` / `marketing.gate.` / `marketing.field.`;
 *   MD-03 采集下限:任务 4 + 门槛 5 + 字段 ≥ 13(防扫描空转);
 *   MD-04 kind 全局唯一(WO-166 令③ 单注册表;跨族同名禁回潮)。
 *
 * 用法:`node scripts/validation/marketing_driver_i18n.mjs [repoRoot]`
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { localeNames } from '../lib/locales.mjs'

const DEFAULT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const LANGS = localeNames(DEFAULT_ROOT)
const DRIVER_ROOT = 'rust/drivers/marketing/src'

/** 嵌套对象路径解析(只认 2 空格缩进的词典结构;值是单行字符串)。 */
export function dictPaths(src) {
  const out = new Set()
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
    const leaf = line.match(/^\s*([A-Za-z0-9_]+):\s*['"]/)
    if (leaf && stack.length) out.add([...stack, leaf[1]].join('.'))
  }
  return out
}

export function scanDriverSource(root) {
  const dir = path.join(root, DRIVER_ROOT)
  const files = []
  const walk = (p) => {
    for (const entry of fs.readdirSync(p, { withFileTypes: true })) {
      const full = path.join(p, entry.name)
      if (entry.isDirectory()) walk(full)
      else if (entry.name.endsWith('.rs')) files.push(full)
    }
  }
  walk(dir)
  const labels = []
  const kindsByFamily = { tasks: [], gates: [] }
  for (const file of files) {
    const src = fs.readFileSync(file, 'utf8')
    for (const m of src.matchAll(/label_key:\s*"([^"]+)"/g)) labels.push(m[1])
    for (const m of src.matchAll(/FieldSpec::new\(\s*"[^"]+",\s*"([^"]+)"/g)) labels.push(m[1])
    const family = file.includes(`${path.sep}tasks${path.sep}`) ? 'tasks' : 'gates'
    for (const m of src.matchAll(/kind:\s*"([^"]+)"/g)) kindsByFamily[family].push(m[1])
  }
  return { labels: [...new Set(labels)], kindsByFamily }
}

export function check(root = DEFAULT_ROOT) {
  const fails = []
  const { labels, kindsByFamily } = scanDriverSource(root)
  const taskLabels = labels.filter(k => k.startsWith('marketing.driver.'))
  const gateLabels = labels.filter(k => k.startsWith('marketing.gate.'))
  const fieldLabels = labels.filter(k => k.startsWith('marketing.field.'))
  if (taskLabels.length < 4) fails.push(`MD-03 任务标签仅 ${taskLabels.length} 条(< 4)`)
  if (gateLabels.length < 5) fails.push(`MD-03 门槛标签仅 ${gateLabels.length} 条(< 5)`)
  if (fieldLabels.length < 13) fails.push(`MD-03 字段标签仅 ${fieldLabels.length} 条(< 13)`)
  for (const key of labels) {
    if (!/^marketing\.(driver|gate|field)\./.test(key)) fails.push(`MD-02 标签键越域:${key}`)
  }
  const allKinds = [...kindsByFamily.tasks, ...kindsByFamily.gates]
  const duplicated = allKinds.filter((k, i) => allKinds.indexOf(k) !== i)
  for (const k of new Set(duplicated)) fails.push(`MD-04 kind 全局重复:${k}`)

  const dicts = {}
  for (const lang of LANGS) {
    const file = path.join(root, 'webui/src/locales', `${lang}.ts`)
    if (!fs.existsSync(file)) {
      fails.push(`MD-01 词典缺失:${file}`)
      continue
    }
    dicts[lang] = dictPaths(fs.readFileSync(file, 'utf8'))
  }
  for (const key of labels) {
    for (const lang of LANGS) {
      if (!dicts[lang]?.has(key)) fails.push(`MD-01 ${lang} 缺词条:${key}`)
    }
  }
  return fails
}

const isMain = process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href
if (isMain) {
  const root = process.argv[2] && !process.argv[2].startsWith('--') ? process.argv[2] : DEFAULT_ROOT
  const fails = check(root)
  if (fails.length) {
    for (const f of fails) console.error(`FAIL  ${f}`)
    process.exit(1)
  }
  console.log('PASS  MD-01…04 营销驱动标签:五语齐备 / 键域正确 / 规模自证 / kind 唯一')
}
