import js from '@eslint/js'
import pluginVue from 'eslint-plugin-vue'
import pluginVueA11y from 'eslint-plugin-vuejs-accessibility'
import pluginVitest from '@vitest/eslint-plugin'
import pluginPlaywright from 'eslint-plugin-playwright'
import { defineConfigWithVueTs, vueTsConfigs } from '@vue/eslint-config-typescript'

/**
 * HORIZON_V1 D12(STK-08)· EN-07/08/09/10 重做:ESLint flat config。
 *
 * 口径(不变):正确性 / 死代码 / 未用符号 = error(必须零);风格类不启用
 * (本仓不引 Prettier,排版由 vue-tsc + 人工评审守,门禁不制造无意义 churn)。
 *
 * EN-07/08:入口从「裸 `typescript-eslint` + 手写 parser」换成官方
 * `@vue/eslint-config-typescript` 的 `defineConfigWithVueTs + vueTsConfigs` ——
 * 这是 create-vue 唯一携带类型感知规则的入口,旧写法结构性拿不到
 * `no-floating-promises`/`no-misused-promises` 一族(实测 `--print-config` 为 undefined)。
 *
 * EN-09:测试面与 e2e 面各挂专项插件(`@vitest/eslint-plugin` /
 * `eslint-plugin-playwright`)。
 *
 * EN-10:`src/components/ui/**` 由**整目录 ignore** 改为**降档 warn** ——
 * 旧形态让该面 5 处 `as any` 永久隐形(全仓 `any` 的 100%);vendored 基元
 * 是不可改的第三方件(改它违栈纪律)⇒ 不豁免目录,只把判据降到「看得见、不阻断」。
 *
 * 两条实测教训(为什么 TS 档必须按 `files` 收窄,见各块注释):
 * - `vueTsConfigs.*` 自带 `projectService: true`,放全局 ⇒ e2e 面 40 文件
 *   "was not found by the project service" 解析错;
 * - 规则块里写 `@typescript-eslint/*` 而该块没注册插件 ⇒ flat config 直接
 *   "could not find plugin" 启动失败。
 *
 * QG-07(§10.60)补:两条**导入面**禁令从 shell 臂等价搬进 lint ——
 * `no-restricted-imports` / `no-restricted-syntax` 看的是**语法位**,而 grep 看的是文本,
 * 于是旧臂每次都要为「注释里提了一句被禁路径」自触发(本站在册三次的共词陷阱)。
 * 搬走的判据不减一分,还多两样:编辑器即时红线、CI 少一次 grep 依赖。
 * 测量同时**否证**了「LINT 类 144 条都该搬」:那些是**退役符号串**禁令,其语义正是
 * 「以任何形态重现都算回潮」⇒ grep 是**更强**仪器,搬过去=降级(因由在册于台账)。
 */

/** MU-01:吐司唯一发射器 = `lib/notify.ts`(四单之「单出口」;两处块共用同一枚常量,禁抄第二份) */
const SONNER_BAN = {
  name: 'vue-sonner',
  message: '吐司一律经 @/lib/notify(notifySuccess/notifyWarn/notifyError/notifyErrorText/notifyBatchResult)',
}

/** V19/OV2-10:提示原语唯一宿主 = `App.vue` + 唯一实现 = `components/app/AppTooltip.vue` */
const TOOLTIP_PRIMITIVE_BAN = {
  group: ['@/components/ui/tooltip', '@/components/ui/tooltip/*'],
  message: '浮层唯一实现 = components/app/AppTooltip.vue(宿主唯一 = App.vue;V19/OV2-10)——业务面禁直取 ui/tooltip 原语',
}

/** LUTETIUM D11(V2-08):前端模块边界 —— 页面禁互引(跨页复用必须下沉 lib/components) */
const PAGE_CROSS_IMPORT_BAN = {
  group: ['@/pages', '@/pages/*'],
  message: '页面禁相互 import(LUTETIUM D11/V2-08);跨页复用的逻辑或组件必须下沉 lib/ 或 components/',
}

/** LUTETIUM D11(V2-08):资源模块自足 —— resources 禁跨资源 import(组合发生在页面层) */
const RESOURCE_CROSS_IMPORT_BAN = {
  group: ['@/api/resources', '@/api/resources/*'],
  message: 'api/resources 禁跨资源 import(LUTETIUM D11/V2-08);资源模块必须自足,组合发生在页面层',
}

/** SD-02/VS-26a:API 消费面唯一出口 = `@/api` barrel(子路径 = 绕过出口的第二条腿) */
const SDK_SUBPATH_BAN = {
  selector: 'ImportDeclaration[source.value=/^@\\/api\\//]',
  message: 'SDK 唯一出口是 @/api barrel(SD-02;直引子路径 = 绕过出口,臂 VS-26a 已搬入 lint)',
}
const BROWSER_GLOBALS = {
  window: 'readonly',
  document: 'readonly',
  localStorage: 'readonly',
  sessionStorage: 'readonly',
  navigator: 'readonly',
  location: 'readonly',
  fetch: 'readonly',
  setTimeout: 'readonly',
  clearTimeout: 'readonly',
  setInterval: 'readonly',
  clearInterval: 'readonly',
  requestAnimationFrame: 'readonly',
  console: 'readonly',
  process: 'readonly',
  URL: 'readonly',
  Blob: 'readonly',
  FormData: 'readonly',
  AbortController: 'readonly',
  Intl: 'readonly',
  matchMedia: 'readonly',
}

export default defineConfigWithVueTs(
  {
    ignores: [
      'dist/**',
      'node_modules/**',
      'test-results/**',
      'playwright-report/**',
      // Playwright trace 解包目录(.gitignore 已含 webui/.tr*/,此处补 lint 豁免):非源码。
      '.tr2/**',
      '.tr3/**',
      'src/node_modules/**',
    ],
  },
  js.configs.recommended,
  pluginVue.configs['flat/recommended'],
  // A11Y:模板级可访问性规则(标签/可点击元素/ARIA);运行为 axe 全路由门禁,
  // 本层把「写模板时就该拦住」的形态提前到编辑器与 CI。
  ...pluginVueA11y.configs['flat/recommended'],
  {
    // 与插件无关的核心口径:全局生效(e2e / node 侧配置也在内)
    languageOptions: { globals: BROWSER_GLOBALS },
    rules: {
      'no-console': ['error', { allow: ['warn', 'error'] }],
      eqeqeq: ['error', 'always', { null: 'ignore' }],
      'no-var': 'error',
      'prefer-const': 'error',
      // 浏览器/DOM 全局由 TS lib.dom 判定;`no-undef` 在 TS 项目里是重复且易假报的门禁
      // (typescript-eslint 官方建议关闭),类型真伪由 vue-tsc 负责。
      'no-undef': 'off',
      // Vue 模板正确性(非风格)
      'vue/no-parsing-error': 'error',
      'vue/no-v-html': 'error',
      'vue/require-toggle-inside-transition': 'error',
      'vue/no-template-shadow': 'error',
      'vue/no-side-effects-in-computed-properties': 'error',
      'vue/no-mutating-props': 'error',
      'vue/no-use-v-if-with-v-for': 'error',
      'vue/require-v-for-key': 'error',
      'vue/multi-word-component-names': 'off',
      // 一个测试文件里定义多个夹具组件是常规形态(页面挂载夹具),不作限制
      'vue/one-component-per-file': 'off',
      // prop 是否给默认值属风格;本项目 props 一律显式必传或可选 + 空值兜底
      'vue/require-default-prop': 'off',
      /**
       * `vue/no-deprecated-filter` 在本仓不可用(显式关闭 + 理由):
       * Vue 3 早已删除 filter 语法,而本仓模板表达式大量使用 TS 类型联合
       * (`:model-value="x as string | undefined"` 等 30 处),该规则把联合符
       * 误判成 filter ⇒ 假红。真·filter 写法(`{{ a | b }}`)在 vue-tsc 与
       * Vue 编译器处必报解析错,不需要本规则兜底。
       */
      'vue/no-deprecated-filter': 'off',
      /**
       * A11Y 标签规则关闭(测量误差,不是豁免缺陷):
       * 本仓表单一律由 `ui/field` 的 `Field/FieldLabel` 组合(单个 `for` + 控件 id),
       * 或由 `Popover`/`Command` 在运行期接线;插件的静态模板分析看不到组合边界,
       * 会对 70 处已带标签的控件报假红。真实判据 = `field-label-a11y.spec.ts`
       * (for 目标存在且控件可聚焦)+ 全路由 axe。
       */
      'vuejs-accessibility/form-control-has-label': 'off',
      'vuejs-accessibility/label-has-for': 'off',
      // 风格类显式关闭(见文件头口径)
      'vue/max-attributes-per-line': 'off',
      'vue/singleline-html-element-content-newline': 'off',
      'vue/multiline-html-element-content-newline': 'off',
      'vue/html-self-closing': 'off',
      'vue/html-indent': 'off',
      'vue/attributes-order': 'off',
      'vue/first-attribute-linebreak': 'off',
      // OPAL_V1 D2:morphicons 的 prop 名 = 驼峰 `reducedMotion`(任务书/臂 OP-07
      // 明令字面量 `reducedMotion="user"`),与连字符风格规则冲突 —— 风格类不启用(文件头口径)。
      'vue/attribute-hyphenation': 'off',
    },
  },
  /**
   * 应用面(唯一被 tsconfig 工程表覆盖的目录)= 类型感知档。
   * EN-08 的判据在此落地:`no-floating-promises` / `no-base-to-string` /
   * `restrict-template-expressions` / `await-thenable` 等真缺陷族全部开成 error。
   */
  {
    files: ['src/**/*.{ts,vue}'],
    extends: [vueTsConfigs.recommendedTypeChecked],
    languageOptions: {
      parserOptions: {
        // 工程表来自 EN-01 三子工程(app 覆盖 src/**)⇒ 只需开 projectService;
        // 不要再列 `allowDefaultProject`(实测:已被工程表覆盖的文件再列即解析错)。
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
      globals: BROWSER_GLOBALS,
    },
    rules: {
      // 未用符号/死代码:零豁免(下划线前缀仅对形参生效)
      'no-unused-vars': 'off',
      '@typescript-eslint/no-unused-vars': ['error', {
        args: 'all',
        argsIgnorePattern: '^_',
        varsIgnorePattern: '^_',
        caughtErrors: 'none',
      }],
      '@typescript-eslint/no-explicit-any': 'error',
      // 动态 import 的类型位置(`Parameters<typeof import('…')>` 类)在 spec 里是既有形态
      '@typescript-eslint/consistent-type-imports': ['error', {
        prefer: 'type-imports',
        disallowTypeAnnotations: false,
      }],
      '@typescript-eslint/no-empty-object-type': 'off',
      /**
       * EN-08 落地实测的三条「关掉并写明理由」(其余 typed 规则一律 error):
       * - `no-unnecessary-type-assertion` 163 处:断言**冗余**而非错误,逐处清理属
       *   排版 churn(与「门禁不制造无意义改动」口径正面冲突)。
       * - `unbound-method` 90 处:绝大多数是 Vue 常规形态(`watch(() => store.x)`、
       *   `@click="store.load"`)—— 规则按「方法引用未绑定」判,框架自己处理绑定。
       * - `require-await` 68 处:SDK/加载器的 `async (): Promise<T>` 签名形态本就是
       *   「返回 Promise 而不 await」,零错误可防。
       */
      '@typescript-eslint/no-unnecessary-type-assertion': 'off',
      '@typescript-eslint/unbound-method': 'off',
      '@typescript-eslint/require-await': 'off',
      /**
       * STACK_V1 MU-01:吐司唯一发射器 = `lib/notify.ts`(四单之「单出口」)。
       * 直引 `vue-sonner` 绕开 MessageKey 类型约束、时长档与 1s 去重,
       * 且 `EXCEPTIONS.md` 绝对禁止清单 4 本就禁第二套反馈通道 ⇒ 编译期拦。
       */
      'no-restricted-imports': ['error', { paths: [SONNER_BAN] }],
    },
  },
  /**
   * QG-07 搬迁两条(逐字等价于原 shell 臂,豁免集与旧 `--glob` 逐条对齐):
   *  · `OV2-10 提示原语第二消费面禁回潮` → `no-restricted-imports.patterns`
   *  · `VS-26a 消费面走 SDK 子路径禁回潮` → `no-restricted-syntax`(selector 只吃 ImportDeclaration,
   *    故**动态 `import()` 与类型位置串不在射程**:那两处出现 `@/api/xxx` 属合法形态,
   *    旧 grep 臂连带禁掉是判据过宽,搬家时一并收窄并在册)
   */
  {
    files: ['src/**/*.{ts,vue}'],
    ignores: ['src/api/**'],
    rules: {
      'no-restricted-syntax': ['error', SDK_SUBPATH_BAN],
    },
  },
  {
    files: ['src/**/*.{ts,vue}'],
    ignores: [
      'src/components/ui/**',
      'src/**/__tests__/**',
      'src/components/app/AppTooltip.vue',
      'src/App.vue',
      'src/tests/host.ts',
    ],
    rules: {
      // 本块整体替换上一块的 `no-restricted-imports` ⇒ 必须把 MU-01 那一条带上(不留第二份常量的分叉)
      'no-restricted-imports': ['error', { paths: [SONNER_BAN], patterns: [TOOLTIP_PRIMITIVE_BAN] }],
    },
  },
  {
    // EN-10:vendored 基元面不豁免目录,降档 warn(看得见、不阻断)。
    // 这些规则命中的全是上游件自带的 `any`/联合位 —— 改它们 = 持私有 fork,违栈纪律。
    files: ['src/components/ui/**'],
    rules: {
      '@typescript-eslint/no-explicit-any': 'warn',
      '@typescript-eslint/no-unsafe-argument': 'off',
      '@typescript-eslint/no-unsafe-assignment': 'off',
      '@typescript-eslint/no-unsafe-call': 'off',
      '@typescript-eslint/no-unsafe-member-access': 'off',
      '@typescript-eslint/no-unsafe-return': 'off',
      '@typescript-eslint/no-redundant-type-constituents': 'warn',
      '@typescript-eslint/no-base-to-string': 'warn',
      '@typescript-eslint/consistent-type-definitions': 'off',
      /**
       * `ui/sonner/Sonner.vue` 是**吐司基元本体**(它 import vue-sonner 是定义现场,
       * 不是第二发射器);`ui/slider` 的 `v-slot="{ modelValue }"` 是 reka-ui 具名
       * 插槽契约。两者都属上游形态 ⇒ 改它们 = 持私有 fork(违栈纪律),在本面关闭。
       */
      'no-restricted-imports': ['error', {
        paths: [{
          name: 'vue-sonner',
          message: '吐司一律经 @/lib/notify(本豁免仅指 ui/sonner 基元定义现场)',
          allowImportNames: ['Toaster', 'toast', 'ToasterProps'],
        }],
      }],
      /**
       * QG-07 搬迁(V26「基元层纯净」= 原臂 `CL-06` / `CL-06b`,豁免集逐字对齐):
       * 基元件只准吃 `@/lib/utils`(注册表原样),业务模块一律禁 —— 反向依赖一旦开,
       * shadcn 注册表就不可重放。
       *
       * 为什么走 `no-restricted-syntax` 而不是 `no-restricted-imports.patterns`:
       * 后者的 pattern 项在 ESLint 9 的 schema 里**没有** `except`(v9 换成
       * `allow/denyImportNames`,而这里要豁免的是**路径**不是导入名)—— 实测把 `except`
       * 写进去 ⇒ 整份配置以 "should NOT have additional properties" 启动失败(本批实踩)。
       * 选择器同时吃 `export … from`(注册表副本的转出行形态)。
       * 刻意**不**列 `@/locales`:那是 R-11 的在册豁免(a11y 关闭标签本地化)。
       */
      'no-restricted-syntax': ['error',
        {
          selector: 'ImportDeclaration[source.value=/^@\\/lib\\/(?!utils\\b)/], ExportNamedDeclaration[source.value=/^@\\/lib\\/(?!utils\\b)/]',
          message: 'V26:components/ui/** 只准依赖 @/lib/utils(基元层纯净;业务轨经包装层)',
        },
        {
          selector: 'ImportDeclaration[source.value=/^@\\/(stores|api|composables|pages)(\\/|$)/], ExportNamedDeclaration[source.value=/^@\\/(stores|api|composables|pages)(\\/|$)/]',
          message: 'V26:基元层禁依赖 stores/api/composables/pages(注册表副本必须可独立重放)',
        },
      ],
      'vue/no-template-shadow': 'off',
    },
  },
  {
    // QG-07:基元层的 `__tests__` 沿旧臂口径豁免(`--glob '!**/__tests__/**'`)——
    // 测试夹具引业务轨是常态(`@/lib/mock-chart-data` 等),不是基元被污染。
    // `files` 必须**只**吃测试目录:写成 `src/components/ui/**` 会让本块覆盖全部基元件
    // 并把上面的纯净 patterns 整片抹掉(本批实踩:负控植入无红 = 判据已死)。
    files: ['src/components/ui/**/__tests__/**'],
    rules: {
      'no-restricted-imports': ['error', {
        paths: [{
          name: 'vue-sonner',
          message: '吐司一律经 @/lib/notify(本豁免仅指 ui/sonner 基元定义现场)',
          allowImportNames: ['Toaster', 'toast', 'ToasterProps'],
        }],
      }],
    },
  },
  {
    files: ['src/**/__tests__/**/*.{ts,vue}', 'src/**/*.spec.ts', 'src/tests/**/*.{ts,vue}'],
    extends: [pluginVitest.configs.recommended],
    rules: {
      /**
       * `expect(实际, 说明)` 的双参形态是本仓测试面的取证轨(vitest 5 支持,
       * 12 处在用,断言失败时直接带出上下文)⇒ 插件的 `maxArgs` 缺省 1 属陈旧判据。
       */
      'vitest/valid-expect': ['error', { maxArgs: 2, alwaysAwait: false }],
      // 夹具内条件分支补断言(按数据形态分支取证)是本仓 e2e-等价用例的常规形态
      'vitest/no-conditional-expect': 'off',
      'vitest/expect-expect': 'off',
    },
  },
  {
    files: ['e2e/**/*.ts'],
    extends: [pluginPlaywright.configs['flat/recommended']],
    languageOptions: {
      parserOptions: {
        // `defineConfigWithVueTs` 会注入 `projectService: true`(为 .vue 的 extraFileExtensions
        // 服务),而 e2e 面**不在任何 tsconfig 工程表内** ⇒ 40 文件全线解析错。
        // 显式关类型感知:e2e 的类型由 `vue-tsc -b`(未来 e2e 子工程)与 Playwright 运行时管。
        projectService: false,
      },
    },
    rules: {
      /**
       * EN-09 挂上插件后按本仓 e2e 实测关四条(其余保持插件缺省):
       * 本仓 e2e 是「取证 + 断言混合」体(m01/v03 一类要在多视口 × 多路由循环里
       * 采集几何值再判定),`no-conditional-in-test`/`no-conditional-expect`
       * 把矩阵化取证本身判成违规(51 处),`no-networkidle` 与 `prefer-web-first-assertions`
       * 与本仓「量计算值/滚动几何」的判据形态冲突。
       */
      'playwright/expect-expect': 'off',
      'playwright/no-standalone-expect': 'off',
      'playwright/no-skipped-test': 'off',
      'playwright/no-conditional-in-test': 'off',
      'playwright/no-conditional-expect': 'off',
      'playwright/no-networkidle': 'off',
      'playwright/prefer-web-first-assertions': 'off',
      'playwright/no-wait-for-timeout': 'warn',
    },
  },
  {
    // 单源本体豁免(它是唯一合法发射点)
    files: ['src/lib/notify.ts'],
    rules: { 'no-restricted-imports': 'off' },
  },
  {
    // LUTETIUM D11(V2-08):页面禁互引 —— 测试文件豁免(被测页正是 import 对象)
    files: ['src/pages/**/*.{vue,ts}'],
    ignores: ['src/pages/__tests__/**'],
    rules: {
      'no-restricted-imports': ['error', { patterns: [PAGE_CROSS_IMPORT_BAN] }],
    },
  },
  {
    // LUTETIUM D11(V2-08):资源模块自足(存量实测 0 互引 ⇒ 直接 error,零豁免)
    files: ['src/api/resources/**/*.ts'],
    rules: {
      'no-restricted-imports': ['error', { patterns: [RESOURCE_CROSS_IMPORT_BAN] }],
    },
  },
)
