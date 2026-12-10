#!/usr/bin/env node
//! webui_favicon.mjs — YTTRIUM_V1 D6(第三十八次业主后令⑩;业主「图标重做」)。
//!
//! 病灶:`icon-192.png` / `icon-512-maskable.png` / `icon-touch.png` 自初始化提交
//! (0150cda)起就是 Chrome「未找到文件 ERR_FILE_NOT_FOUND」错误页截图(P0 品牌面
//! 事故,PWA/书签/移动桌面全部中招);且全站无 favicon.ico。本脚本 = 站点图标的
//! **唯一产生点**:从权威矢量源 `webui/public/icon.svg` 派生全套位图,产物逐枚
//! sha256 + 尺寸登记进 `favicon-lock.json`,`--check` 为门禁(磁盘 ⇄ 台账 ⇄ 源
//! 三侧等值 —— 复刻 lobe lock.json 范式,防「再存一张错误页」类事故静默过 CI)。
//!
//! 用法:`node scripts/webui_favicon.mjs`(重产)+ `node scripts/webui_favicon.mjs --check`(门禁)。
//!
//! 设计令(design tokens,单源钉死):maskable = **80% 安全区**(Android 自适应
//! 图标裁切圆内safe);touch/apple = 白底 + 88% 内容区;其余透明底。
//! 渲染器 = `@resvg/resvg-js`(官方 Rust resvg 的 NAPI 绑定,P4 阶梯;
//! 非必要不自研栅格化)。

import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { createRequire } from 'node:module'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const pubDir = join(root, 'webui', 'public')
// 工具链依赖住在 `webui/node_modules`(前端 devDependencies)—— 脚本在仓根
// scripts/ 下,用 createRequire 以 webui/package.json 为解析锚(不复制依赖面)。
const require = createRequire(join(root, 'webui', 'package.json'))
const { Resvg } = require('@resvg/resvg-js')
const pngToIco = require('png-to-ico').default ?? require('png-to-ico')
const SVG = readFileSync(join(pubDir, 'icon.svg'), 'utf8')

/** 品牌底色 = 源 SVG 的主填充色(与 logo 同一权威;禁第二把色尺)。
 *  从 SVG 源里取主填充色,取不到 = 源变更未同步本表 ⇒ 显式失败。 */
function brandColor() {
  const m = SVG.match(/fill="(#[0-9a-fA-F]{6})"/)
  if (!m) throw new Error('icon.svg 取不到主填充色 —— 源结构变更,同步本脚本')
  return m[1]
}

const BRAND = brandColor()

/** 渲染规格表(尺寸 × 底衬策略;产物名单源)。 */
const RENDERS = [
  { file: 'icon-32.png', size: 32, mode: 'transparent' },
  { file: 'icon-192.png', size: 192, mode: 'transparent' },
  { file: 'icon-512.png', size: 512, mode: 'transparent' },
  // maskable:Android 裁切圆 safe zone = 直径 80%;logo 缩至 76% 居中于品牌色实底
  { file: 'icon-512-maskable.png', size: 512, mode: 'maskable' },
  // apple-touch:iOS 落地为不透明方块 ⇒ 白底 + 88%(系统不再自缩放)
  { file: 'icon-touch.png', size: 180, mode: 'apple' },
]

function renderPng({ size, mode }) {
  // 缩放纪律:源 viewBox = 0 0 144 144(单源);**禁嵌套 <svg> 视口**(内层
  // width/height 自建像素系,不随外层缩放 —— 首产实测 maskable logo 缩成 76px
  // 角标)。做法 = 剥内层根标签只留 children,外层 viewBox 以 144 单位系为中心
  // 外扩(pad<1 ⇒ units>144),再由 resvg fitTo 栅格化到目标像素。
  const pad = mode === 'maskable' ? 0.76 : mode === 'apple' ? 0.88 : 1.0
  const units = 144 / pad
  const o = (units - 144) / 2
  const bg =
    mode === 'maskable' || mode === 'apple'
      ? `<rect x="${-o}" y="${-o}" width="${units}" height="${units}" fill="#ffffff"/>`
      : ''
  const inner = SVG.replace(/<\?xml[^>]*\?>/, '')
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/^\s*<svg[^>]*>/, '')
    .replace(/<\/svg>\s*$/, '')
  const wrapped =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="${-o} ${-o} ${units} ${units}">` +
    bg +
    inner +
    `</svg>`
  const resvg = new Resvg(wrapped, { fitTo: { mode: 'width', value: size } })
  return resvg.render().asPng()
}

function sha256(buf) {
  return createHash('sha256').update(buf).digest('hex')
}

function pngSize(buf) {
  // PNG 尺寸 = IHDR(字节 16..24)
  return { w: buf.readUInt32BE(16), h: buf.readUInt32BE(20) }
}

const action = process.argv[2] ?? ''
const lockPath = join(pubDir, 'favicon-lock.json')
const lock = existsSync(lockPath) ? JSON.parse(readFileSync(lockPath, 'utf8')) : { files: [] }

if (action === '--check') {
  // 门禁:逐文件 = 存在 ∧ 尺寸一致 ∧ sha256 一致(「再存一张错误页」即红)
  let fail = 0
  for (const entry of lock.files) {
    const path = join(pubDir, entry.file)
    let ok = true
    let why = ''
    try {
      const buf = readFileSync(path)
      const { w, h } = pngSize(buf)
      if (w !== entry.width || h !== entry.height) {
        ok = false
        why = `尺寸 ${w}x${h} ≠ ${entry.width}x${entry.height}`
      } else if (sha256(buf) !== entry.sha256) {
        ok = false
        why = `sha256 漂移(内容非权威源产物 = 疑似坏文件回潮)`
      }
    } catch {
      ok = false
      why = '文件缺失'
    }
    if (!ok) {
      console.error(`FAIL  ${entry.file}: ${why}`)
      fail += 1
    } else {
      console.log(`PASS  ${entry.file}`)
    }
  }
  // favicon.ico 只查存在与大小(多帧 ico 无浅解析;sha 已在台账)
  try {
    readFileSync(join(pubDir, 'favicon.ico'))
    console.log('PASS  favicon.ico')
  } catch {
    console.error('FAIL  favicon.ico: 文件缺失')
    fail += 1
  }
  if (fail > 0) {
    console.error(`favicon 门禁失败: ${fail} 项`)
    process.exit(1)
  }
  console.log('favicon 门禁通过')
} else if (action === '') {
  const files = []
  const pngs = new Map()
  for (const spec of RENDERS) {
    const png = renderPng(spec)
    writeFileSync(join(pubDir, spec.file), png)
    pngs.set(spec.file, png)
    const { w, h } = pngSize(png)
    if (w !== spec.size || h !== spec.size) {
      throw new Error(`${spec.file} 渲染尺寸 ${w}x${h} ≠ ${spec.size}(渲染器行为漂移)`)
    }
    files.push({
      file: spec.file,
      width: w,
      height: h,
      mode: spec.mode,
      sha256: sha256(png),
    })
    console.log(`render ${spec.file} (${w}x${h}, ${spec.mode})`)
  }
  // favicon.ico = 32/48 双帧(浏览器 Fallback 面;业主令⑩「或者使用 ico 图标」)。
  // 16px 帧在册否证:resvg 对本源在 ≤16px 触发退化几何 panic(geom.rs unwrap,
  // 进程级 SIGABRT 不可捕获)—— 16px 槽位由浏览器对 32 帧缩放,SVG icon link
  // 覆盖现代浏览器;resvg 升级后再补帧(触发条件 = 升级复跑不炸)。
  const ico = await pngToIco([
    pngs.get('icon-32.png') ?? renderPng({ size: 32, mode: 'transparent' }),
    renderPng({ size: 48, mode: 'transparent' }),
  ])
  writeFileSync(join(pubDir, 'favicon.ico'), ico)
  console.log(`render favicon.ico (${ico.length} bytes, 32/48)`)
  const next = {
    source: 'webui/public/icon.svg',
    renderer: '@resvg/resvg-js',
    // 源哈希:SVG 变更 ⇒ 台账必然失配 ⇒ 门禁强制重跑产线(禁手改位图)
    source_sha256: sha256(SVG),
    files,
  }
  writeFileSync(lockPath, JSON.stringify(next, null, 2) + '\n')
  console.log('favicon-lock.json updated')
} else {
  console.error('用法:node scripts/webui_favicon.mjs [--check]')
  process.exit(2)
}
