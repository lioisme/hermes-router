// QG-06(业主第十五次后令⑯的机检化):入口首帧不得预载图表块。
//
// 判据必须**按内容**认块,不能按块名:删掉自研 `manualChunks` 之后,Vite 缺省分包把
// @unovis 族打进了名为 `StatCards.vue_vue_type_script_setup_true_lang-*.js` 的块里 ——
// 旧 CI 臂用 grep 'charts|unovis' 匹配 modulepreload 行,对这种块名**恒不命中** =
// 一条永远不会红的臂(本仓「判据量盒不量墨」同型)。
//
// 为什么 modulepreload 就是正确的探针:Vite 只把**入口 chunk 的静态依赖**写进
// index.html 的 modulepreload 清单(懒载路由不进),所以「清单里没有图表块」等价于
// 「首页关键路径不含图表库」。
//
// 两条自证闸(防空转):
//  ① 图表块集合非空 —— 若 @unovis 整体消失,本判据失去对象,必须显式失败并要求改判;
//  ② 入口确有 modulepreload 或零预载两种形态都要打印出来,零预载是**通过**而非跳过。
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

const ROOT = process.argv[2] || '.'
const DIST = join(ROOT, 'webui', 'dist')
const HTML = join(DIST, 'index.html')

let html
try {
  html = readFileSync(HTML, 'utf8')
} catch {
  console.error(`缺构建工件:${HTML}(先跑 npm run build)`)
  process.exit(1)
}

// 块名 → 文件;图表块判据 = unovis 包的**代码形态**(`UNOVIS_NONCE` 为其稳定内部常量,
// 打包后必有该符)而非全文子串 —— OPAL_V1 D12 的致谢文案(五语 `credits.unovis` +
// AboutPage 台账 anchors)也含 `unovis` 项目名,全文匹配会把入口共享块误判成图表块
// (实测 dist-BmAcDYoX 假红)。
const assetsDir = join(DIST, 'assets')
const chartChunks = new Set(
  readdirSync(assetsDir)
    .filter((f) => f.endsWith('.js'))
    .filter((f) => readFileSync(join(assetsDir, f), 'utf8').includes('UNOVIS_NONCE')),
)
if (chartChunks.size === 0) {
  console.error('自证闸失败:产物里找不到任何含 unovis 的 chunk ⇒ 本判据无对象,请改判或登记。')
  process.exit(1)
}

const preloads = [...html.matchAll(/rel="modulepreload"[^>]*href="([^"]+)"/g)].map((m) =>
  m[1].replace(/^\/+/, ''),
)
const hits = preloads.filter((href) => chartChunks.has(href.split('/').pop()))

console.log(`图表块 ${chartChunks.size} 枚 · 入口 modulepreload ${preloads.length} 枚 · 命中图表块 ${hits.length} 枚`)
if (hits.length) {
  console.error('入口预载了图表块(首页白付图表库字节):', hits.join(', '))
  process.exit(1)
}

// ── IC-03:入口 chunk 不得携带非中文语种的词典文本 ────────────────────────────
//
// 这条是 §9「产物判据」格里一直没勾的那一半(另两条 = 上面的零图表预载 + gzip 档)。
// 抽样口径刻意**不硬编码具体文案**:从 `webui/src/locales/<lang>.ts` 源文本里取
// 「长度 ≥12、不含转义与插值、且不出现在 zh.ts 里」的字面量,前 8 枚作样本 ——
// 硬编码一份"抽查表"就是第二份真值,词典改词时它会先变成假红或假绿(本站在册教训)。
//
// 三条自证闸,防「扫了个空东西」当通过:
//  ① 入口 chunk 里必须能命中 ≥1 枚 **zh 独有**串(否则要么没解析到入口,要么词典全没了);
//  ② 每语种样本 ≥3 枚(少于则说明源文件形态变了,抽样失效);
//  ③ 抽到的非中文串必须在**某个非入口 chunk** 里找得到 —— 找不到不是"更省"而是
//     "词典被摇掉",语言切换当场坏,必须红。
const LOCALES_DIR = join(ROOT, 'webui', 'src', 'locales')
const readDict = (l) => readFileSync(join(LOCALES_DIR, `${l}.ts`), 'utf8')
const zhSrc = readDict('zh')
const zhHtml = html

const ENTRY_RE = /<script[^>]*type="module"[^>]*src="([^"]+)"/
const entryHref = ENTRY_RE.exec(html)?.[1]
if (!entryHref) {
  console.error(`自证闸失败:index.html 里找不到入口 <script type="module" src>(HTML 形态变了?)`)
  process.exit(1)
}
/**
 * **首帧闭包** = 入口 script + 全部 `modulepreload` 文件(vite 8 / rolldown 逼出的改判)。
 *
 * 旧判据吃「入口那一个文件」,前提来自 Rollup:入口被写成一个大文件,词典就在里面。
 * rolldown 默认把入口拆成 81 KB 的壳 + 13 枚静态子块 ⇒ 中文词典随子块搬出入口,
 * 于是自证闸①(入口里必须有 zh 串)当场红 —— 症状像"判据坏了",实为**判据的前提**变了。
 * 用户首帧真付的字节一直是这批预载闭包,所以闭包既是正确作用域,也是**更强**的仪器:
 * 旧写法会放过「词典藏进被预载的子块」这一类回潮,现写法不放过。
 */
const closureFiles = [entryHref.replace(/^\/+/, ''), ...preloads]
const entryText = closureFiles
  .map((rel) => {
    try { return readFileSync(join(DIST, rel), 'utf8') }
    catch { return '' }
  })
  .join('\n')
const closureBasenames = new Set(closureFiles.map(rel => rel.split('/').pop()))

/** 源文本里的「可当指纹」字面量:长、无转义、无插值、非键名 */
function fingerprints(src) {
  return [...new Set([...src.matchAll(/: '([^'\\{}]{12,})'/g)].map(m => m[1]))]
}

const zhOnlySamples = fingerprints(zhSrc).filter(s => !s.startsWith('©')).slice(0, 8)
if (zhOnlySamples.filter(s => entryText.includes(s)).length === 0) {
  console.error('自证闸失败:首帧闭包(入口 + 预载)里一枚 zh 词典串都找不到 ⇒ 抽样/闭包识别已失效,本判据不可信')
  process.exit(1)
}

const otherChunks = readdirSync(assetsDir)
  .filter(f => f.endsWith('.js') && !closureBasenames.has(f))
  .map(f => [f, readFileSync(join(assetsDir, f), 'utf8')])

let lazyFails = 0
for (const lang of ['en', 'ja', 'ko', 'pt']) {
  const samples = fingerprints(readDict(lang))
    .filter(s => !zhSrc.includes(s) && !zhHtml.includes(s))
    .slice(0, 8)
  if (samples.length < 3) {
    console.error(`自证闸失败:${lang} 只抽到 ${samples.length} 枚独有串(<3)⇒ 抽样失效`)
    process.exit(1)
  }
  const inEntry = samples.filter(s => entryText.includes(s))
  const outside = samples.filter(s => otherChunks.some(([, t]) => t.includes(s)))
  if (inEntry.length) {
    lazyFails += 1
    console.error(`IC-03:${lang} 有 ${inEntry.length}/${samples.length} 枚词典串仍在首帧闭包:${inEntry.slice(0, 3).join(' / ')}`)
  }
  else if (outside.length === 0) {
    lazyFails += 1
    console.error(`IC-03:${lang} 的样本串在**任何** chunk 里都找不到 ⇒ 词典被摇掉(切换语言会坏),不是"更省"`)
  }
}
console.log(`IC-03:首帧闭包 ${closureFiles.length} 枚 chunk · ${(entryText.length / 1024).toFixed(0)} KB 原始 · 四语词典 ${lazyFails ? '抽样未通过 ⇒ 见上' : '抽样零命中(装载已在闭包外)'}`)
if (lazyFails) process.exit(1)

// ── TH-12(THALLIUM_V1 D3.2/F-04):index.html 体量预算 ─────────────────────────
//
// 背景:V238 起品牌 sprite 内联进 index.html(外链 `<use>` 在现代 Chromium 全灭,
// 在册否证),HTML 因此从 ~2 KB 跳到 ~750 KB —— 这笔字节是**范式的代价**,不是回归;
// 但「范式允许大」≠「可以静默无限长」:池升级(sprite 只增不减的现势)会逐次抬大
// 首帧文档,而既有两条判据(图表预载/词典闭包)对 HTML 体量零感知。
//
// 预算 = **sprite 产物实际大小 + 50 KB 文档余量**:HTML 超预算只可能因为
// ① sprite 变大(须显式登记后重算,禁静默漂移)或 ② 有人往 index.html
// 模板/插件里塞了新东西(这条就是闸)。取磁盘 sprite 大小作基准 = 预算随池演进
// 自动对齐,池更新不需要动本文件;50 KB 余量覆盖压缩/转义/首帧脚本等文档固有部分。
const spritePath = join(ROOT, 'webui', 'public', 'brand-sprite.svg')
let spriteBytes
try {
  spriteBytes = readFileSync(spritePath).length
} catch {
  console.error(`缺 sprite 产物:${spritePath}(先跑 node scripts/webui_sprite.mjs)`)
  process.exit(1)
}
const HTML_BUDGET_SLACK = 50 * 1024
const htmlBudget = spriteBytes + HTML_BUDGET_SLACK
const htmlBytes = Buffer.byteLength(html)
const htmlOk = htmlBytes <= htmlBudget
console.log(`TH-12:index.html ${(htmlBytes / 1024).toFixed(0)} KB / 预算 ${(htmlBudget / 1024).toFixed(0)} KB(sprite ${(spriteBytes / 1024).toFixed(0)} KB + 余量 50 KB)${htmlOk ? '' : ' ⇒ 超'}`)
if (!htmlOk) {
  console.error(`index.html 超预算:超出 ${((htmlBytes - htmlBudget) / 1024).toFixed(0)} KB。核对 ① 池是否升级(sprite 变大 ⇒ 显式登记后重算预算)② index.html 模板/插件是否新增了内容(THALLIUM V242 纪律:内联进文档的元素必须零几何收口,新增内联物须过此闸)。`)
  process.exit(1)
}
// TH-02(V242/R-01):内联 sprite 根 svg 必须零几何收口 —— 参与布局的行内
// 替换元素会把 #app 下推(Appbar 错位病灶正身;dev 无此插件,构建产物是唯一取证面)。
const ROOT_TAG = /<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg"[^>]*aria-hidden="true"[^>]*style="[^"]*width:0[^"]*height:0/
if (!ROOT_TAG.test(html)) {
  console.error('TH-02:内联 sprite 根 svg 缺零几何收口(aria-hidden + width:0/height:0)⇒ Appbar 错位回潮(V242)。检查 vite.config.ts::inlineBrandSprite。')
  process.exit(1)
}
console.log('TH-02:内联 sprite 根收口在位(aria-hidden + 零几何)')

// ── XN-16(XENON_V1 D7.3/D8):变体全量轨 = 路由级懒载,首帧零成本 ──────────────
//
// 模型厂商图鉴页要「全面利用全部素材」(第四十次业主后令④)⇒ 变体全量轨
// (`webui/src/assets/vendor-variants.gen.svg`,≈1.1 MB)经 `?raw` 内联进该页。
// 这条闸把两件事钉死:
//  ① **它不得进首帧闭包**(入口 script + modulepreload)—— 进了就等于首页白付 1.1 MB;
//  ② **它有显式体量上限** —— 池升级导致变体膨胀必须显式登记后重算,禁静默漂移
//     (与 TH-12 同纪律;判据按内容认块,不按块名)。
// 判据按内容:`id="t:` 只出现在变体轨里(主 sprite 无变体 symbol,V244)。
const VARIANT_MARKER = 'id="t:'
const VARIANT_BUDGET_KB = 1400
const variantChunks = readdirSync(assetsDir)
  .filter((f) => f.endsWith('.js'))
  .filter((f) => readFileSync(join(assetsDir, f), 'utf8').includes(VARIANT_MARKER))
if (variantChunks.length === 0) {
  console.error('XN-16 自证闸失败:产物里找不到含变体轨的 chunk ⇒ 图鉴页素材链断了(判据无对象)')
  process.exit(1)
}
let variantFail = 0
for (const f of variantChunks) {
  const kb = readFileSync(join(assetsDir, f)).length / 1024
  if (closureBasenames.has(f)) {
    console.error(`XN-16:变体轨进了首帧闭包(${f})⇒ 首页白付 ${kb.toFixed(0)} KB(须保持路由级懒载)`)
    variantFail += 1
  }
  if (kb > VARIANT_BUDGET_KB) {
    console.error(`XN-16:变体轨 chunk 超预算 ${kb.toFixed(0)} KB > ${VARIANT_BUDGET_KB} KB(${f})⇒ 池升级须显式登记后重算`)
    variantFail += 1
  }
  console.log(`XN-16:变体轨 chunk ${f} ${kb.toFixed(0)} KB / 预算 ${VARIANT_BUDGET_KB} KB · 首帧闭包外 ${closureBasenames.has(f) ? '否 ⇒ 超' : '是'}`)
}
if (variantFail) process.exit(1)

