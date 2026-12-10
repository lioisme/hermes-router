import { readFileSync } from 'node:fs'
import { fileURLToPath, URL } from 'node:url'
import tailwindcss from '@tailwindcss/vite'
import vue from '@vitejs/plugin-vue'
import type { Plugin } from 'vite'
import { defineConfig } from 'vitest/config'
import { migrateStorageNamespace, STORAGE_KEYS } from './src/lib/storage'
import { ALL_LANGS, DOCUMENT_LANGS } from './src/locales/langs'
import { KNOWN_REDIRECT_PATHS, PRIVATE_PREFIXES, SEO_ROUTES } from './src/lib/seo'
import zhDict from './src/locales/zh'
import enDict from './src/locales/en'
import jaDict from './src/locales/ja'
import koDict from './src/locales/ko'
import ptDict from './src/locales/pt'

// 后端默认 127.0.0.1:2017（--port/--bind 可覆盖）；无 CORS，dev 必须同源代理
const apiTarget = process.env.HERMES_ROUTER_API_TARGET ?? 'http://127.0.0.1:2017'

/**
 * STACK_V1 QG-08 + DM-03 + HY-01:首帧内联腿改**构建期生成**。
 *
 * 旧形态在 `index.html` 里手写两段 IIFE,并把 `hermes-router:theme` / `hermes-router:brand`
 * 两个键名**再抄一遍**(该文件自己的注释承认是「登记式重复」)⇒ 键名有三处真相,
 * 改名即静默失去首帧能力(闪烁回到 V22 之前的形态)。现在:
 * - 键名与语种表只出自 `src/lib/storage.ts` / `src/locales/langs.ts`(本文件 import);
 * - `index.html` 只留 `<!--first-frame-->` 与 `%...%` 两个占位符;
 * - 内联串保持 ES5 语法(无 import、无 const/箭头)且零品牌字面量(V22:
 *   无缓存 = 标题维持中性 'Loading…',不出现任何厂牌词)。
 *
 * 语种位是 HY-01 的执行体:`<html lang>` 与 pre-paint 的 `documentElement.lang`
 * 都出自同一份清单(缺省 = 清单首项,非硬编码 `zh-CN`)。
 */

/** 读仓根 `Cargo.toml` 的 `[workspace.package].version`(构建期一次;缺失 = 'dev') */
function projectVersion(): string {
  try {
    const cargo = readFileSync(fileURLToPath(new URL('../Cargo.toml', import.meta.url)), 'utf8')
    const m = /\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m.exec(cargo)
    return m?.[1] ?? 'dev'
  }
  catch {
    return 'dev'
  }
}

function firstFrame(): Plugin {
  const script = [
    ';(function () {',
    '  try { (' + migrateStorageNamespace.toString() + ')(' + JSON.stringify(Object.values(STORAGE_KEYS)) + ', localStorage) } catch (e) {}',
    '  var K = ' + JSON.stringify({
    theme: STORAGE_KEYS.theme,
    brand: STORAGE_KEYS.brand,
    lang: STORAGE_KEYS.lang,
    }) + ';',
    '  var L = ' + JSON.stringify(ALL_LANGS) + ';',
    '  var D = ' + JSON.stringify(DOCUMENT_LANGS) + ';',
    '  function get(k) { try { return localStorage.getItem(k) } catch (e) { return null } }',
    '  function lang() {',
    '    var s = get(K.lang); if (s && D[s]) return s;',
    "    var n = (navigator.language || '').toLowerCase();",
    '    for (var i = 0; i < L.length; i++) { if (n.indexOf(L[i]) === 0) return L[i] }',
    '    return L[0];',
    '  }',
    '  document.documentElement.lang = D[lang()];',
    "  var t = get(K.theme) || 'auto';",
    "  var dark = t === 'dark' || (t === 'auto' && window.matchMedia('(prefers-color-scheme: dark)').matches);",
    "  document.documentElement.classList.add(dark ? 'dark' : 'light');",
    '  try {',
    '    var raw = get(K.brand); if (!raw) return;',
    '    var b = JSON.parse(raw);',
    '    if (b && b.name) document.title = b.name;',
    '    if (b && b.vars) { for (var p in b.vars) {',
    '      if (Object.prototype.hasOwnProperty.call(b.vars, p)) document.documentElement.style.setProperty(p, b.vars[p]);',
    '    } }',
    '  } catch (e) { /* ignore */ }',
    '})();',
  ].join('\n')
  return {
    name: 'hermes-router:first-frame',
    transformIndexHtml(html) {
      return html
        .replace('<!--first-frame-->', `<script>\n      ${script}\n    </script>`)
        .replaceAll('%DEFAULT_LANG%', DOCUMENT_LANGS[ALL_LANGS[0]])
    },
  }
}

// YTTRIUM_V1 D4.3(V238):sprite **内联注入**(取代外链方案 —— 外部引用
// `<use>` 在现代 Chromium 全灭(同文档引用才展开;两轮实证 + MDN 已知行为),
// 构建期把 sprite 注入 index.html 顶部 = 同文档引用恒活,零运行时请求)。
//
// THALLIUM_V1 D3(R-01/V242,第三十九次业主后令③):内联后**根 svg 零几何收口**
// 是硬义务 —— 上期注入的裸根 `<svg>`(无宽高无隐藏样式)在同文档内是参与布局的
// 行内替换元素(HTML 缺省 300×150),把 `#app` 连同 Appbar 整体下推(业主亲证
// 「Appbar 错位」;仅 build 态可见,dev 无此插件)。外链时代的「根上禁尺寸样式」
// 否证针对的是*被 `<use>` 引用的独立文档视口*;同文档实例化走 `<symbol>` viewBox,
// 收口不影响引用展开。标准形态 = `aria-hidden + position:absolute; width:0;
// height:0; overflow:hidden`(HTML5 sprite 惯例;判据 e2e v03 布局组 + TH-02 臂)。
function inlineBrandSprite(): Plugin {
  return {
    name: 'inline-brand-sprite',
    apply: 'build',
    transformIndexHtml(html) {
      const sprite = readFileSync('./public/brand-sprite.svg', 'utf8')
      const body = sprite
        .replace(/<\?xml[^>]*\?>/, '')
        .replace(/<!--[\s\S]*?-->/g, '')
        // 根收口(V242):首个根开标签必须带 aria-hidden 与零几何内联样式。
        .replace(
          '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">',
          `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" aria-hidden="true" style="position:absolute;width:0;height:0;overflow:hidden">`,
        )
      return html.replace('<body>', () => `<body>${body}`)
    },
  }
}

/**
 * UNQUADUNIUM_V1 令①:公开面检索元数据落盘。
 *
 * 单源 = `src/lib/seo.ts`(路径 + 词典键)+ `src/locales/*`(五语文案)；
 * 产物 = `dist/seo-manifest.json`，由 rust-embed 编入并在文档腿读取
 * (`rust/interface/platform/src/web.rs`)。构建期缺键 = 直接失败，
 * 禁「服务端拿到空 description 静默上线」。
 */
const SEO_DICTS: Record<string, unknown> = {
  zh: zhDict,
  en: enDict,
  ja: jaDict,
  ko: koDict,
  pt: ptDict,
}

function dictValue(dict: unknown, key: string): string {
  let cur: unknown = dict
  for (const part of key.split('.')) {
    if (!cur || typeof cur !== 'object') break
    cur = (cur as Record<string, unknown>)[part]
  }
  if (typeof cur !== 'string') throw new Error(`[seo-manifest] 词典缺键: ${key}`)
  return cur
}

function seoManifest(): Plugin {
  return {
    name: 'hermes-router:seo-manifest',
    apply: 'build',
    generateBundle() {
      const routes = SEO_ROUTES.map(r => ({
        path: r.path,
        indexable: r.indexable,
        publicWhen: r.publicWhen ?? null,
        title: Object.fromEntries(ALL_LANGS.map(l => [l, dictValue(SEO_DICTS[l], r.titleKey)])),
        description: Object.fromEntries(ALL_LANGS.map(l => [l, dictValue(SEO_DICTS[l], r.descriptionKey)])),
      }))
      this.emitFile({
        type: 'asset',
        fileName: 'seo-manifest.json',
        source: JSON.stringify({
          routes,
          privatePrefixes: PRIVATE_PREFIXES,
          knownRedirects: KNOWN_REDIRECT_PATHS,
          langs: ALL_LANGS,
          siteDescription: Object.fromEntries(ALL_LANGS.map(l => [l, dictValue(SEO_DICTS[l], 'seo.site')])),
        }),
      })
    },
  }
}

export default defineConfig({
  /**
   * NICKEL_V1 D6(业主第四十八次后令⑥):**项目版本**构建期注入 —— 单源 = 仓根
   * `Cargo.toml` 的 `[workspace.package].version`(仓库版本号唯一事实源,AGENTS §CI/CD)。
   * 消费方 = `lib/project.ts::PROJECT_VERSION`(关于页项目段);对账件 =
   * `scripts/validation/project_version.mjs --check`(Cargo.toml ⇄ 注入 ⇄ 产物字节三侧等值)。
   */
  define: {
    __PROJECT_VERSION__: JSON.stringify(projectVersion()),
  },
  plugins: [vue(), tailwindcss(), firstFrame(), inlineBrandSprite(), seoManifest()],
  // HY-02:缓存目录点名到 webui 根。缺省时 vitest 会把 `.vite/vitest` 落到
  // `src/node_modules/` 下(它按测试文件的公共根 `src/` 解析),于是**源码树里长出一个
  // node_modules** —— 与「src = 源码」的直觉相反,也是 `import.meta.glob` 扫源码时的意外命中面。
  cacheDir: 'node_modules/.vite',
  build: {
    // HORIZON D6(业主拍板 V-5):品牌图标一律以图片文件形态进产物,方便维护
    // 管理。回调对品牌资产目录返回 false = 永不内联(强制出 dist/assets/*.svg
    // 文件);其余资产维持 Vite 缺省(≤4096B 内联)。背景:Vite 内联 SVG 时把
    // `"` 改写为字面单引号,曾使 mask 方案的未加引号 url() token 变
    // bad-url-token(ICO-01)⇒ `<img>` 单范式 + 真实文件 URL 同时根除该链,
    // 且 e2e v03 依赖 dist/assets/*.svg 文件可断言(HZ-05 禁 data URI 回潮)。
    assetsInlineLimit: (filePath: string) =>
      /assets[\\/]lobe[\\/]/.test(filePath) ? false : undefined,
    /**
     * STACK_V1 QG-04:**缺省零 source map**,只在 CI 点名时产。
     *
     * 缺省关不是图快 —— 交付形态是 `rust-embed` 把 `webui/dist` **整目录**嵌进二进制
     * 并由 SPA fallback 腿原样下发,`.map` 一旦在里面 = 把源码公开给任意访客。
     *
     * 实测(本仓构建,非推测):写 `sourcemap: env === 'hidden'`(布尔)等于 `true` ⇒
     * 产物里会多出 `//# sourceMappingURL=` 注释,剥离 `.map` 后浏览器留下**悬空引用**
     * (devtools 一片 404)。合法取值是字符串 `'hidden'`:产 map 而不写注释,JS 字节与
     * 缺省构建逐字相同、173 枚 chunk 名/哈希不动。⇒ map 可与任一次同源码构建配对,
     * 但 CI 仍按「同一次构建先产 map → 上传工件 → 剥净 → 才交 `webui-dist`」走,少一步都不行。
     * 用途 = 用户贴来的压缩栈(`diagnosticsDump()` 那一条)能离线符号化回源码行。
     */
    sourcemap: process.env.HERMES_ROUTER_SOURCEMAP === 'hidden' ? 'hidden' : false,
    /**
     * RHODIUM_V1 D16(业主要求⑯)→ STACK_V1 QG-06:**这里刻意没有 `manualChunks`**。
     *
     * D16 当年加命名组是为了「@unovis 不随 StatCards 下发」。实测两件事都反了:
     * - 命名组会把**未指派的共享件**就近吸进该组(`src/lib/utils.ts` 的 `cn()` 被全站共用,
     *   结果落进 `charts`)⇒ 入口对图表块成了**静态**依赖,首页无条件 modulepreload
     *   288 KB raw / 95.7 KB gzip(≈全站 JS gzip 的 15%);把 `cn()` 再单独成块也仍有
     *   残余静态边(实测入口唯一跨块依赖依旧是 charts)。
     * - 删掉命名组后交给 Vite 缺省分包:入口预载图表块数 = **0**,而含 @unovis 的那块
     *   (207 KB)只被 `UsagePortalPage` / `UsageAdminPage` / `ProviderModelsPage` /
     *   `TrendMetricMenu` 静态引用 —— 即**本来就要画图**的那几页,D16 的诉求自动成立。
     *
     * 判据住在 CI(需要构建工件):「chunk budget — 入口零图表预载」步调
     * `scripts/validation/chunk_budget.mjs` —— 它按**内容**认块(缺省分包把 @unovis 打进
     * `StatCards.vue_…` 块,grep 块名恒空转),并带两条自证闸(缺工件即红、无图表块即红)。
     * 原判据点名的 `output.advancedChunks` 在钉版工具链上不存在(rollup 4.63.1 /
     * vite 6.4.3 类型与实现零命中)。
     * 何时该重新引入命名组:出现「用 StatCards 但不画图」的页面时(届时按页分包,
     * 而不是给依赖起别名)。
     */
  },
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
      // Unovis 图组件才用 ELK;本项目不加载图布局,替换以免 EPL-2.0 代码进入发行物。
      'elkjs/lib/elk.bundled.js': fileURLToPath(new URL('./elkjs-stub.ts', import.meta.url)),
    },
  },
  server: {
    port: 5173,
    strictPort: true,
    proxy: {
      '/v1': apiTarget,
      '/auth': apiTarget,
      '/admin': apiTarget,
      '/health': apiTarget,
      '/metrics': apiTarget,
      // OBSIDIAN D2:dev 代理补齐同源路由族。生产走 rust-embed 同源所以从未暴露,
      // 但缺 '/public' 会使 GET /public/config 在 dev 恒 404 ⇒ 品牌/开关/验证码
      // 策略永不加载(前端静默停留在未就绪态);缺 '/upstream-oauth' 同理使
      // 免鉴权回调(FOUNDRY V17)在 dev 不可达。
      '/public': apiTarget,
      '/upstream-oauth': apiTarget,
      // BISMUTH_V1:仅回调腿入 API 代理;`/payments/:topupNo` 结果页属 SPA 文档腿
      '/payments/notify': apiTarget,
    },
  },
  test: {
    environment: 'jsdom',
    include: ['src/**/__tests__/**/*.spec.ts'],
    setupFiles: ['src/tests/setup.ts'],
    /**
     * STACK_V1 QG-02:覆盖率门槛(此前 `coverage` 键 0 处 ⇒ 446 例用例无面积约束)。
     *
     * 阈值取**实测现值下取整**(排除 vendored `components/ui/**` 与测试自身后的真实分母:
     * lines 60.22% / statements 59.08% / functions 55.11% / branches 54.65%)。
     * Q6 原文写「先 60% 起」,但门槛的意义是**只能往上抬的棘轮**,不是一个当下就红的数字;
     * 抬到 60 由后续迁移自然贡献(每加一片真覆盖就抬一次),不得反过来删用例凑数。
     * 本次数值自 58.79% 抬到 59.08% 的来源 = QG-03 拆掉浮层打桩后,`AppTooltip` 与其
     * 真子件第一次被用例行走到 —— 棘轮的第一次「只准上抬」在此兑现。
     */
    coverage: {
      provider: 'v8',
      reporter: ['text-summary', 'json-summary'],
      reportsDirectory: 'node_modules/.coverage',
      include: ['src/**/*.{ts,vue}'],
      exclude: [
        'src/components/ui/**',
        'src/**/__tests__/**',
        'src/**/*.spec.ts',
        'src/tests/**',
        'src/**/*.d.ts',
      ],
      thresholds: { lines: 60, statements: 59, functions: 55, branches: 54 },
    },
    pool: 'forks',
    maxWorkers: 2,
    // 每个测试文件的首个用例要承担 Vue SFC 编译 + 依赖图 transform 的冷启动成本
    // (实测 ~10s,远超 vitest 默认 5s)。超时属「首次编译」而非「用例慢」,
    // 故在此显式抬高阈值,杜绝冷缓存下的假阴性(与 CI 首次跑同形)。
    testTimeout: 20_000,
    hookTimeout: 20_000,
  },
})
