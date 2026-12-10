/**
 * 表格列宽**地板**单源(HORIZON_V1 D2;OBSIDIAN_V1 D1 扩响应式与操作列定宽;
 * **OBSIDIAN_V2 D1 两项收口**:业主要求①「不横滑看全」+ 要求⑤「内容表头对齐」)。
 *
 * ## NEPTUNIUM_V1 D1/D2(第七十四次业主令①②③)→ FERRUM_V1 D1(第八十次业主令①)
 * → **ZINC_V1 D1(第八十一次业主令①;ADR-ZN-01)改判为 v3.1**
 *
 * 令② 要求「无论什么语言…自动…禁止对某个指标、表头定制」。NEPTUNIUM 期把本表的 `mdPx`
 * 降为「值域地板」，但**地板即渲染目标**在典型值远短于声明宽时仍产 void
 * （审计 FR-01/02：模型列 288 而典型名 ~150、Token 列 176 而双行内容 ~90）。
 * FERRUM 期立 v3：列宽 = 运行期内容水线，但富余 `δ ≤ STRETCH_MAX_PX` **均摊全列**
 * ⇒ 间距仍是容器宽的函数（审计 ZN-01）。
 *
 * **本批标准 v3.1**（`lib/colWidth.ts`，ADR-ZN-01）：
 *  * **列宽 = 运行期内容水线** —— `max(表头墨宽(当前语言), 本列实测值墨宽, 内容下界 56px)
 *    + 2×cellPadding + ε`；富余**零分配**（δ 腿与 `STRETCH_MAX_PX` 物理退役），
 *    容器富余**全数**落末列（表尾留白带）；**无吸收列、无均摊、无 align-end、无逐指标宽度目标**；
 *  * **本表的 `cls` 是「截断上界」的唯一运行时来源**（只压**值侧**，不许把表头压到溢出
 *    ——表头无省略载体）；`mdPx` **退出渲染面**，只作预算记账与黄金向量输入
 *    （`column_slack.mjs` 的「零渲染目标」臂守：渲染面引用 `mdPx`/`COL_MD_PX` 即红）；
 *    无名控件列（勾选/操作）例外：零表头零值域，声明宽即控件几何，且操作列的几何
 *    必须由**图标尺寸 + 间距 + 内边距**派生（{@link COL_ACTION_INK_PX}），禁手写魔数；
 *  * **`KNOWN_MAX_PX.label` 物理退役** —— 实测其登记值(122.1)是**回退字体**读数
 *    （真载 Inter 146.0，低估 19.6%，审计 T-04）；列头墨宽的唯一事实源改为
 *    `scripts/validation/header_ink_matrix.mjs`（真载字体 × 五语 × 全站列头对）**加**运行期测量。
 *    本表只登记**值域**墨宽（可穷举、与语言无关的那一类）。
 *  * 档位宽度字面量仍须**完整**（Tailwind 只扫完整候选串，禁拼接）；容器断点仍是 `--container-stack`(46rem)。
 *
 * ## 要求⑤:一列一串
 * 旧形态把一列拆成两个字符串 —— `w`(表头用,只有宽度)与 `cls`(单元格用,宽度 +
 * 对齐 + tabular-nums)。表头按惯例取 `w` 就**必然**左对齐而内容右对齐,实测 21 处
 * 错配。故删掉 `w`:表头与单元格吃同一个字符串 ⇒ 错配在类型上不可表达。
 *
 * ## 要求①:896px 预算不变量(与 Table.vue 的堆叠断点同值)
 * `Table.vue` 在容器宽 < 56rem(896px)时把行转为「标签 + 值」堆叠卡片,≥896px 才用
 * 表格形态。因此只要**每表 md 档名义总宽 ≤ 896px**,任何视口都不可能需要横向滑动:
 * 窄档堆叠、宽档放得下,由构造保证。超限即红测(`metrics.spec.ts` 的逐表预算断言)。
 * 旧 V-1 裁决「表内可横滑、页级不可」据此退役。
 */
export interface ColumnSpec {
  /** 唯一的列样式声明位:<TableHead> 与 <TableCell> 共用同一串 */
  readonly cls: string
  /**
   * md 档**预算记账**宽(px);预算断言与黄金向量消费。
   *
   * **ZINC_V1 D1(v3.1)**:本值**退出渲染面** —— 渲染宽的唯一来源是
   * `lib/colWidth.ts` 的运行期内容水线(基宽)+ 末列尾带。`mdPx` 现在只回答两个问题:
   * ①「七列预算 Σ ≤ 896」是否成立(布局可行性证明);②「截断上界与登记值域墨宽
   * 证据一致」是否成立(`column_slack.mjs` ③)。
   * `fixed` 档必须与 `cls` 里的宽档串同值(判据对账);`flex` 档在宽容器走
   * 「吃剩余宽」形态,本值只作预算记账。
   * ⚠ 渲染面(`StackTable.vue` / `colWidth.ts` / `pages/**` / `components/app/**`)
   * 出现 `mdPx`/`COL_MD_PX` 即红(`column_slack.mjs` 的「零渲染目标」臂)。
   */
  readonly mdPx: number
  /**
   * CLARITY D8(业主要求⑦):该列的数据形态是否**可预测**(有上限)。
   *
   * - `fixed` = 可预测(时间/日期/枚举/整数/金额/开关)⇒ 档宽必须容纳**已知最长文案**
   *   (见 `KNOWN_MAX_PX`),**禁挂省略件** —— 业主原话:「像时间、角色、Token 用量等
   *   可预测或有上限的数据是要求完整展示的」。
   * - `flex` = 不可预测(名称/URL/邮箱/IP/备注)⇒ 必须走 `TruncatedText`
   *   (真截断才挂 Tooltip),禁裸 `overflow-hidden` 无声裁切。
   */
  readonly fit: 'fixed' | 'flex'
}

/**
 * 档位工厂。
 *
 * STRATUM_V1 D13(业主要求⑪):`fit:'flex'` 档在 md 及以上**不设宽度**
 * (容器 `w-auto`)⇒ `table-fixed` 才把剩余宽度分给可伸缩列,消除「前段挤、右半空」。
 * 旧形态 `fit` 只是 lint 语义位、CSS 零消费 ⇒ 每张表的名义宽之和小于容器时,
 * 浏览器把富余按比例摊给**所有**列(含可预测列),既撑破实测下限又留右侧空白。
 * `mdPx` 仍登记该档的**参考宽**,仅供预算与 KNOWN_MAX_PX 对账用。
 */
/**
 * CHROMA_V1 D2(业主要求②「表格右侧空白要利用上」)· 档位宽度**只准随表容器判定**。
 *
 * 旧形态把档位宽写成视口变体 `md:`(48rem=768),而卡片档断点写成**容器**查询
 * (`StackTable.vue` 的 `@container (width < 46rem)` = 736)⇒ 两把尺子:
 * 容器宽 ∈ [736, 768) 时(平板 / 分窗 / 侧栏展开的窄桌面)真表档生效而 `md:` 未生效,
 * 格宽停在 base 档(`w-16`/`w-32`),整表比容器窄约 160px ⇒ 业主所见右侧空白带。
 * 现:两侧同吃容器,断点数值与 `TABLE_STACK_MAX_PX` 的等值由 `metrics.spec` 绑定测试守。
 *
 * ⚠ **容器变体必须整串写字面量**(`'@min-stack:w-44'`),禁 `'@min-stack:' + wide` 拼接:
 * Tailwind 只扫源码里的**完整候选串**,不执行拼接 ⇒ 拼出来的档位一条规则都不会生成
 * (实测 `dist/*.css` 里 `@container (min-width: 46rem)` 计数 = 0,整表静默退回 base 档宽)。
 */
const CT_AUTO = '@min-stack:w-auto'

/**
 * **表格值对齐的唯一契约(LUTETIUM_V2 D7,业主第六十九次令⑪,2026-10-15):
 * 纵向重力居中 + 横向左对齐**。
 *
 * 判源链(四轮,按「最新令意优先」):HOLMIUM_V1 D10 令⑩「台账十列全部值水平居中」
 * → ERBIUM_V1 D1 令①「一律左对齐」→ YTTERBIUM_V1 D8 令⑧「值重力居中」(令牌
 * `CT_CENTER` 挂七档)→ **LUTETIUM_V2 D7 令⑪ 再改判**:令牌**物理退役**,七档
 * (`check`/`datetime`/`date`/`num`/`metric`/`badge`/`state`)回归列档缺省左贴;
 * 纵向由基元 `ui/table/TableCell.vue` 的 `align-middle` 承担(本档不再有任何
 * 文本方向声明)。
 *
 * 三件事实必须一起读,否则会退回「注释与声明相反」(审计 LU-39):
 *  ① **横向** = 缺省左贴(`text-align` 不写 = 基元 `TableHead` 的 `text-left`),
 *     七档的宽度语义(`w-*` / `CT_AUTO` / `mdPx`)**逐字不变** —— 本次只摘方向,
 *     不动宽度(`KNOWN_MAX_PX` 与预算判据的输入面因此零漂移);
 *  ② **纵向** = 基元 `align-middle`(纵向与横向是两根轴:旧令⑧ 把「重力居中」
 *     读成横向居中,令⑪ 的「重力」= 纵向 middle,横向另有明文左对齐);
 *  ③ 非左贴**只剩一处在册豁免**（`COL.action` 的 `text-right`，行尾归位带 V38）
 *     —— FERRUM_V1 D1 / ADR-FR-02 把 `StackTable` 的 `alignEnd` opt-in 末列归位带
 *     **改判退役**：末列右缘锚定由「尾带吸收」（余数 R 落末列）承担，ink 保持左贴
 *     （旧归位带把余量放末列 ink 左侧 = 直接打断与前一列的间距，业主反例之二）。
 *
 * `CT_CENTER` / `COL_CENTER` / `centerSpec` / `centerFlexSpec` /
 * `CENTER_EXEMPT_TIERS` / `isCenterTier` **全部物理退役**:水平居中既已作废,
 * 「居中豁免登记表」就失去了指称对象(不是「先留着以防回潮」—— 留着就是第二个
 * 事实源,审计 LU-40 的同串双常量正是这么长出来的)。
 */
const spec = (base: string, wide: string, mdPx: number, fit: 'fixed' | 'flex', extra = ''): ColumnSpec => ({
  cls: `${base} ${fit === 'flex' ? CT_AUTO : wide}${extra ? ` ${extra}` : ''}`,
  mdPx,
  fit,
})

/**
 * THULIUM_V1 D1(业主第六十七次令①):**有界 flex 档** —— 截断 + Tooltip 语义照
 * `flex` 档规矩(不可预测长值 ⇒ TruncatedText),但宽档**钉死宽度**而非 `w-auto`
 * 吸收剩余宽。
 *
 * 根因(2026-10-13 e2e_boot 真网关实测 @1440):请求台账四枚 flex 列
 * (模型/端点/IP/Key)在 `table-fixed` 下**等分**剩余宽(各 182px,表 min-width
 * 1560px)⇒ Key 名称列与 URL 长文本列同档同宽,短 Key 名(含无 Key 的 JWT 调用
 * 显 `—`)在格内留出最大 152px void,Key 文字到时间文字的墨迹间距在 16–168px
 * 间随内容漂移 = 业主所见「间距太大」。间距不是令牌失控,是列宽档位与列职责
 * 脱节 ⇒ 次要标识列(Key 名称 / 消费者双行)改用本档,剩余宽回流长文本列。
 */
const boundedSpec = (base: string, wide: string, mdPx: number, extra = ''): ColumnSpec => ({
  cls: `${base} ${wide}${extra ? ` ${extra}` : ''}`,
  mdPx,
  fit: 'flex',
})

/**
 * STRATUM_V1 D13(业主要求⑪):两个数字**必须分开**——
 *
 * - `TABLE_STACK_MAX_PX` = `StackTable` 的卡片档上限(容器宽小于它才转「标签 + 值」);
 * - `TABLE_CONTENT_MIN_PX` = 表格档下我们**保证**的最窄内容宽 = 1280 视口在
 *   「侧栏 288 + 页 gutter 48 + CardContent 48」之后的容器宽(算术见
 *   历史任务书 §2.8)。
 *
 * 旧实现让二者同值(896)⇒ 1280 桌面的表格**恰好**落入卡片档,这就是业主看到
 * 「内容右对齐 / 前面挤在一起 / 右侧还有空白」的算术级根因。
 * 现:窄于此断点才卡片化;≥736px 走真表,可伸缩列(`fit:'flex'`)吃剩余宽度。
 */
export const TABLE_STACK_MAX_PX = 736

/** 表格档保证的最窄内容宽;逐表预算 = Σ`fixed` 名义宽 + 88×`flex` 列数 ≤ 本值。 */
export const TABLE_CONTENT_MIN_PX = 896

/**
 * **稠密台账的独立横滚例外**(EUROPIUM_V1 D6,第六十一次业主令④「表格列表中所有内容
 * 都禁止被截断」)。
 *
 * 请求台账 = 12 列(含 3 枚双行度量列),Σ 名义宽 ≈ 1736px > 896 预算 ⇒
 * 「不横滚」与「不截断」二者不可兼得。业主裁定:该表**单表**改吃独立横滚宿主
 * (沿用既有 `StackTable` 的 `data-hscroll` + `ui/table/Table.vue` 的 `overflow-x-auto`,
 * 由 `StackTable` 的 `wide-scroll` prop 在样式块里下 `min-width`)⇒ 窄容器横滚而非压缩/裁切。
 *
 * 本清单 = 该例外的**唯一登记位**:预算门禁跳过这些文件,并对其断言 `wide-scroll` 在位
 * (防「登记了却忘了 opt-in」⇒ 静默退回压缩)。路径以 `src/` 为根。
 */
// THORIUM D7(令⑦):两台账表体上收 `ModelCallsCard` 唯一实现 ⇒ 登记载体随搬家。
export const SCROLL_TABLES: readonly string[] = [
  'components/app/ModelCallsCard.vue',
  // WO-141 令①:模型目录退役出本清单 —— 仅 8 列吃 1760px 表宽下限 = 间距被拉大、
  // 桌面必横滚(业主令①);去 wide-scroll 后列宽按内容水线收缩,零横滚。
  // FERRUM 同律(业主令④):识别注册表去 wide-scroll,列取有界档 + 省略号。
]

/**
 * **有界档(ref)适用表登记**(THULIUM_V1 D1,业主第六十七次令①):本清单 =
 * 唯一登记位(仿 {@link SCROLL_TABLES} 先例)——两请求台账的 Key/消费者列取
 * `COL.ref`(128px 钉宽、不吸收剩余宽)。根因 = `COL.name` flex 档与端点/IP
 * 等分剩余宽 ⇒ Key↔时间墨迹间距 16–168px 漂移(实测,见 `boundedSpec` 注)。
 * 双向判据(metrics.spec):登记表内必须挂 `COL.ref`;登记表外页面禁引用。
 * 路径以 `src/` 为根。
 */
// THORIUM D7(令⑦):登记载体随表体上收搬家(同 SCROLL_TABLES)。
export const REF_COLUMN_TABLES: readonly string[] = [
  'components/app/ModelCallsCard.vue',
  // 识别注册表:显示名/标识/模式串取有界档(禁 wide-scroll 后收窄长文本列)。
  'components/app/IdentificationPanel.vue',
]

/** 历史名(门禁与文档大量引用);语义已改为「卡片档上限」,禁再当预算用。 */
export const TABLE_COLLAPSE_MAX_PX = TABLE_STACK_MAX_PX

/**
 * 每枚 `flex` 列在预算里占的最小宽度(可伸缩,但零宽不可读)。
 * 15D D05 起请求列表固定 10 列;flex 实际走 `w-auto` + `min-w-0` + truncation,
 * 64px 是可读下限,不再用 88px 高估(高估会让 10 列契约无法通过预算判据)。
 */
export const FLEX_COL_MIN_PX = 64

/* ────────────────────────────────────────────────────────────────────────────
 * ZINC_V1 D1（v3.1；INV-ZN-02「零写死」）—— **无名控件列的几何派生**
 *
 * 旧形态把操作列宽写成 128（`w-32`）与 104（`KNOWN_MAX_PX.action`）两枚手写数：
 * 后者是「三枚 icon-sm + 两处 gap-1」的口算结果，前者是「给它留点余量」的经验值。
 * 两枚数各自独立、谁都不由控件几何派生 ⇒ 控件尺寸一改（图标档 32 → 36），
 * 两枚数都不会红（审计 ZN-02 的「逐指标定制」形态）。
 *
 * 现：几何**派生**自三枚控件事实（图标按钮边长 / 按钮间距 / 内边距），
 * 手写数只剩 Tailwind 的 `w-32` 字面量（框架限制：候选串必须整串写），
 * 而它与派生值的一致性由 `column_slack.mjs` 的「墨宽有界档双侧」判据守。
 * ──────────────────────────────────────────────────────────────────────────── */

/** 图标按钮边长（px）—— 基元 `ui/button` 的 `icon-sm` 档（32px 见方）。 */
export const ICON_BUTTON_PX = 32

/** 行内并置图标按钮的间距（px）—— `gap-1` = 4px。 */
export const ICON_BUTTON_GAP_PX = 4

/** 操作列**最多**并置的图标按钮数（超过即溢出内容盒 ⇒ 该数就是宽度上界的证据）。 */
export const ACTION_BUTTONS_MAX = 3

/**
 * 操作列**内容需求**（px，派生值）= 三枚图标按钮 + 两处间距 = 104。
 *
 * 判据侧（`column_slack.mjs` ③「墨宽有界档双侧」）把它当 `action` 档的**登记值域墨宽**：
 * 声明上界必须 ∈ `[本值 + 内边距, 本值 + COLUMN_SLACK_PX]`（= `[120, 160]`，
 * 现行 `w-32` = 128 ✓）。控件几何一改，本值随之变，判据随之变 —— 手写魔数不再可能。
 */
export const COL_ACTION_INK_PX =
  ACTION_BUTTONS_MAX * ICON_BUTTON_PX + (ACTION_BUTTONS_MAX - 1) * ICON_BUTTON_GAP_PX

/**
 * 各档「已知最长文案」的字形实测宽(`fixed` 档 + **有界 flex 档**同吃本表;
 * 后者登记的是**列头**文案宽 —— 表头无截断载体,溢出即压相邻列)。
 *
 * ⚠ **测量条件必须随值登记,否则数值不可复现**(STRATUM_V1 D13 实测教训):
 * 旧登记(`datetime` 137.9 / `date` 77.8 / `num` 72.4)写着「14px Inter Variable +
 * tabular-nums 实测」,但 137.9 恰是**回退字体**下同一串的宽度(`sans-serif` 量得 137.9,
 * 已载入的 `Inter Variable` 量得 156.5)⇒ 全部 `fixed` 档系统性窄约 13%,
 * 桌面真表档每一列时间戳都溢出内容盒 13px(e2e `m01` [iii] 在 1280 实测报出,
 * 与业主 要求⑪「前段挤压」同族)。复测条件 = 等 `document.fonts.status === 'loaded'` 后,
 * 在 `text-sm` 语境(14px)下建一枚 `font-variant-numeric: tabular-nums` 的 span,
 * 取 `createRange().selectNodeContents(el)` 的 `getBoundingClientRect().width`。
 * 结果侧兜底 = e2e `m01` [iii](比内容盒量墨;登记再偏小就在真渲染档位上直接红),
 * 故此处不需要额外门禁件 —— 只要别再用「页面刚打开那一瞬」的读数。
 */
export const KNOWN_MAX_PX = {
  /** `2026-09-23 06:56:51`(`formatDateTime` 全站唯一形态) */
  datetime: 156.5,
  /** `2026-09-22`(`formatDate`) */
  date: 90.8,
  /** `12,345,678`(formatNumber 精确千分位;`formatQty` 缩写后更短) */
  num: 80.2,
  /** 复选框 16px */
  check: 16,
  /** 启停列一枚 Switch(`ui/switch` 缺省档 `w-8` = 32px;`after:-inset-x-3` 仅命中区不计几何) */
  state: 32,
  /**
   * 操作列内容需求（**派生值**，ZINC_V1 D1/INV-ZN-02）——
   * 旧形态是手写 `104`（「三枚 icon-sm + 两处 gap-1」的口算结果，与控件几何零绑定）；
   * 现由 {@link COL_ACTION_INK_PX} 从 `ICON_BUTTON_PX`/`ICON_BUTTON_GAP_PX`/`ACTION_BUTTONS_MAX`
   * 三枚控件事实派生 ⇒ 图标档一改，本值与判据同时动。
   */
  action: COL_ACTION_INK_PX,
  /** 单钮操作列(WO-126 D6):1×ICON_BUTTON_PX(32);判据同 action 派生律 */
  solo: ICON_BUTTON_PX,
  /*
   * NEPTUNIUM_V1 D2b：`label: 122.1` **物理退役**（第七十四次业主令②）。
   *
   * 退役理由（两条，都可复跑）：
   *  ① 该值是**回退字体**读数 —— 逐 0.1px 等于「未渲染目标文本 ⇒ webfont 未装载」时的宽度；
   *     真载 Inter 实测 146.0（pt `Modo de precificação`），低估 19.6%（审计 T-04）；
   *  ② 列头墨宽**随语言变**，把它登记成**一个全局数**在结构上就是错的（令②「禁止对某个
   *     指标、表头定制」）。现：列头墨宽的唯一事实源 = 运行期测量（`lib/colWidth.ts`）
   *     + 常驻取证器 `scripts/validation/header_ink_matrix.mjs`（真载字体 × 五语 × 全站列头对）。
   * 本表自此只登记**值域**墨宽（可穷举、与语言无关）。
   */
} as const satisfies Record<string, number>

export const COL = {
  /** 勾选列(批量域);**令⑪**:横向取列档缺省左贴(Checkbox 是控件,左贴 = 行首对齐) */
  check: spec('w-10', '@min-stack:w-12', 48, 'fixed'),
  /** 日期时间列(`formatDateTime`);176 = 已载入 Inter 墨宽 156.5 + 内边距 16
   *  (旧 160 档是按回退字体 137.9 定的 ⇒ 桌面档溢出 13px,STRATUM D13 实测改判)
   *  **令⑪**:值左贴(旧令⑧ 的横向居中随 `CT_CENTER` 退役) */
  datetime: spec('w-32', '@min-stack:w-44', 176, 'fixed', 'tabular-nums'),
  /** 纯日期列(`formatDate` / 日桶);**令⑪**:值左贴 */
  date: spec('w-24', '@min-stack:w-28', 112, 'fixed', 'tabular-nums'),
  /**
   * 实体主标识列(名称 / 提供商 ID / 上游模型 ID;副行承载次要标识)。
   * CLARITY_V1 D8:176 → 160 —— 本档是 `flex`(按定义就要截断 + Tooltip),
   * 宽度属版面偏好而非实测下限;让出 16px 给按字形实测定的 `datetime`/`badge`,
   * 使「不横滑」预算(Σmd ≤ 896)在 7 列表上仍然成立。
   */
  name: spec('w-32', '@min-stack:w-40', 160, 'flex', '@min-stack:min-w-40'),
  /**
   * **模型名列(PLUMBUM_V1 D3,第七十一次业主令③)** —— 请求台账首列(sticky)专用档。
   *
   * 令③ 逐字:「模型请求列表中,模型的指标要求**完整显示模型名称**,目前有模型名称
   * 被省略的现象」。值域 = 管理员配置的平台模型名(**可枚举且必须完整**)⇒ 取
   * `fit:'fixed'` 语义(**禁挂省略件**;旧形态走 `name` 档 `fit:'flex'` + `TruncatedText`
   * = 判据方向错位)。宽度 = 「最长模型名墨宽」档:288px(`w-72`)内容盒 ≈276px,
   * 扣行首成败竖线位(~15px)+ 品牌图标 16px + 两处 6px 间距 ⇒ 文本区 ≈233px
   * ≈ 31 字符 @7.4px,覆盖 `vm-<model>-<vendor>-<yyyymmdd>` 形态的典型长名;
   * 该表 `wide-scroll`(独立横滚宿主,Europium D6)⇒ 变宽由表体横滚吸收,零挤压邻列。
   *
   *  **FERRUM_V1 D1(标准 v3,ADR-FR-01)**:288 降格为**截断上界** —— 渲染宽由运行期
   *  值墨测量驱动(典型名 ~150 ⇒ 列宽 ~168,业主所报「模型↔思考强度 void」结构性消除);
   *  仅当实测值墨宽超过 `w-72` 内容盒时按 288 截断。
   */
  model: spec('w-40', '@min-stack:w-72', 288, 'fixed', 'whitespace-nowrap'),
  /**
   * **次要标识列**(Key 名称 / 消费者双行;THULIUM_V1 D1,令①):有界 flex 档 ——
   * 截断 + Tooltip 语义照旧,宽档 128px(`w-32`)钉死不吸收剩余宽。旧形态用
   * `name` 档(`w-auto`)与端点/IP 等分剩余宽 = Key↔时间墨迹间距 16–168px
   * 漂移的根因(实测读数见 `boundedSpec` 注)。128px 覆盖多数 Key 名全显,
   * 超长走截断 + Tooltip(flex 档规矩);剩余宽回流模型/端点/IP 长文本列。
   */
  ref: boundedSpec('w-24', '@min-stack:w-32', 128),
  /** 长文本属性列(邮箱 / 归属 / 备注 / IP) */
  text: spec('w-36', '@min-stack:w-56', 224, 'flex', '@min-stack:min-w-56'),
  /**
   * **端点列(POLONIUM_V1 D3,第七十二次业主令②)** —— 请求台账专用**有界**档。
   *
   * 令② 逐字:「每一个指标都应当有最小的长度,比如目前端点、IP 等的长度太短了」。
   * 根因(CW-01,实测 @1440):本列原吃 `text` 档,而该档 `fit:'flex'` ⇒ `spec` 工厂把它
   * 在宽档换成 `w-auto`,固定布局下与 IP 一起**等分**剩余宽 1560−1472=88px ⇒ 各 **44px**
   * (内容盒 28px),典型端点上送串(见 e2e 夹具的 `request_path` 取样)被截到两个字符。
   *
   * 地板 = 典型值墨宽 + 内边距:典型长端点串 144px(回退字体实测;已载入 Inter
   * 约 +10% ⇒ 158)⇒ 176(`w-44`)内容盒 ≈166 可覆盖;窄档 144。语义照 `boundedSpec`
   * ⇒ 超长端点仍截断 + Tooltip(端点不可枚举)。
   */
  endpoint: boundedSpec('w-36', '@min-stack:w-44', 176),
  /**
   * **IP 列(POLONIUM D3)**:地板 = IPv4 全串墨宽 + 内边距。`203.0.113.244` 93.6px
   * (回退字体;Inter 约 +10% ⇒ 103)⇒ 128(`w-32`)内容盒 ≈118 覆盖 IPv4;
   * IPv6 长串仍走截断 + Tooltip(`boundedSpec` 语义)。
   */
  ip: boundedSpec('w-24', '@min-stack:w-32', 128),
  /**
   * 数值列(请求 / Token / 成功率 / 延迟 / 费用);**CHROMIUM_V1 C-1:文本一律左贴(R6),
   *  度量只保留 tabular-nums(Q2★A)—— 旧形态是全站唯二右贴来源之一。104 = 已载入 Inter 墨宽 80.2 + 16
   *  (旧 96 档按回退字体 72.4 定 ⇒ 八位千分位差 0.2px 越内容盒)
   *
   *  **YTTERBIUM_V1 D8(业主令⑧)** 的「值居中」由 **LUTETIUM_V2 D7 令⑪**
   *  反向改判(2026-10-15):回归 C-1 的左贴 —— 度量值左贴后 `tabular-nums` 的
   *  等宽特性仍在(同列数字逐行同位),而宪审 CHR-03b 禁的「右贴 + tabular-nums」
   *  旧串与左贴/居中都不相干。
   *  ⚠ 注释内禁出现被扫类名字面量(同词自红教训):此处用自然语言描述,不抄旧串。
   */
  num: spec('w-16', '@min-stack:w-26', 104, 'fixed', 'tabular-nums'),
  /**
   * **双行度量列**(EUROPIUM_V1 D5,第六十一次业主令④)。
   *
   * Token / 费用 / 延迟三格 = **恒双行多值**(两枚图标 + 两枚数值 / 两枚标签 + 两枚数值),
   * 单行 `num` 档(104px)装不下 ⇒ 溢出即被 td 基线 `overflow-hidden` **静默左右裁切**
   * (V-EU-11 业主实报「Token 用量栏不是左侧被截断就是右侧被截断」)。
   * 本档 = 双行内容的宽度地板(176px);列宽地板由 e2e 墨迹实测守(AC-04)——
   * 双行内容不是单一「最长字形串」,不进 `KNOWN_MAX_PX`(该表只登记单行文案实测宽)。
   *
   *  **YTTERBIUM_V1 D8(业主令⑧)** 的横向居中由 **LUTETIUM_V2 D7 令⑪** 改判:
   *  列档回归左贴,三格的**格内**主轴同批改 `justify-start`
   *  (`TokenUsageCell`/`CostCell`/`LatencyCell` —— 列档 text-align 管不到 flex
   *  子项主轴,两处必须同向,否则「td 左贴、格内仍居中」)。
   *
   *  **FERRUM_V1 D1(标准 v3,ADR-FR-01)**:176 降格为**截断上界** —— 渲染宽由运行期
   *  值墨测量驱动(双行内容典型 ~90 ⇒ 列宽 ~108,业主所报「Token↔费用 void」结构性消除)。
   */
  metric: spec('w-24', '@min-stack:w-44', 176, 'fixed', 'tabular-nums'),
  /**
   * 徽标列(路由策略 / 钱包流水类型 / 核销状态 / 事件类型)。
   * CLARITY_V1 D8 定为 `flex`:实测最长词条 `Weighted Round Robin`(12px 字形
   * 126.1px + Badge 自身 `px-2` = 142px)远超任何合理定宽,按「不可预测长值」
   * 处理(可截断 + Tooltip 看全值);业主点名的「角色」徽标不在本档
   * (它在 `name` 单元格内,见 UsersPage 身份列合流)。
   *
   *  **令⑪**:回归列档缺省左贴(async 旧令⑧ 的横向居中退役);
   *  仍保持 `fit:'flex'`(截断 + Tooltip 语义未变)—— 本次只摘方向,不改宽度语义。
   */
  badge: spec('w-16', '@min-stack:w-28', 112, 'flex', '@min-stack:min-w-28'),
  /** 行内启停列(仅一枚 Switch;旧形态误用 badge 档 = 白占 48px 预算);
   *  **令⑪**:控件随列档左贴 */
  state: spec('w-12', '@min-stack:w-16', 64, 'fixed'),
  /**
   * 凭证可见性行内切换列（WO-151 令③立档；**WO-154 令④改判**）：值 = 行内 `Select`。
   * 旧 112px + `text-xs` + `truncate` 是「缩字号绕档宽」反例，且列宽引擎在 state 列
   * 量不到触发器盒时塌到表头墨宽 ⇒ 文字区≈4px（业主实证截断）。现档按五语最长词
   * （ja「プライベート」≈84px）+ 触发器内边距 40px + 单元格内边距 16px 取 144px；
   * 文案回到正文档、零截断（控件盒由 `select-trigger` 原子采集面测量）。
   */
  visibility: spec('w-36', '@min-stack:w-36', 144, 'fixed'),
  /**
   * **多语言标签列**（YTTERBIUM_V1 D9 第六十八次业主令⑨ 立档；
   * **NEPTUNIUM_V1 D1/D2 第七十四次业主令①②③ 改判**）—— 「思考强度 / 计价模式」
   * 一类**列头与值都是可译文本**的列。
   *
   * 三段史（防再次读反）：
   *  ① YTTERBIUM 期：该两列原挂 `state`(64px)，pt 长词在 `table-fixed` +
   *     `whitespace-nowrap` 下被静默左右裁切 ⇒ 立本档，取 176px 容纳 pt 列头；
   *  ② 2026-10-15 复测：发现登记墨宽（122.1）本身是**回退字体**读数（真载 Inter 146.0，
   *     低估 19.6%），且 `TableHead` 当时**无** `overflow-hidden` ⇒ 溢出列头真压邻列
   *     （审计 T-02/T-04）；
   *  ③ **本批改判**：列宽改由运行期派生（`lib/colWidth.ts`）—— 列头墨宽按**当前语言**
   *     实测，本档的声明宽**降格为截断上界**（值侧；表头侧不受上界压低）。因此 176px
   *     这个「为 pt 列头预留」的常量**整体作废**：zh 下本档收窄到紧凑值（业主所报
   *     「间距太大」直接消除），pt 下由表头侧自动升到 164（不再依赖任何手登记数）。
   *
   * 保留 `truncate` 载体（`boundedSpec`）+ `fit:'flex'` 语义：值域是不可穷举的可译文本，
   * 超长值走「真截断 + Tooltip 看全」（V25 对偶）。结果级判据 = e2e `j19` 五语墨宽探针
   * 与新门禁 `scripts/validation/header_ink_matrix.mjs`。
   */
  label: boundedSpec('w-20', '@min-stack:w-28', 112, 'truncate'),
  /**
   * 操作列:必须定宽(禁回 `w-0`,OBSIDIAN D1 实测取证);宽度容多枚等宽图标按钮。
   *
   * **ZINC_V1 D1(v3.1;INV-ZN-02)**:`w-32`(=128)是 Tailwind 候选串的**截断上界**,
   * 其**证据**由控件几何派生 —— `COL_ACTION_INK_PX`(=104)+ 内边距 16 = 120 ≤ 128 ≤ 120 + slack 56
   * （`column_slack.mjs` ③ 断言）。控件尺寸一改,派生值与判据同时动,手写魔数不再可能。
   */
  action: spec('w-20', '@min-stack:w-32', 128, 'fixed', 'text-right'),
  /**
   * 单钮操作列(WO-126 D6 令⑥,目录行菜单单动作):几何派生同 `action` 律 ——
   * ink = 1×ICON_BUTTON_PX(32)+ 内边距 16 = 48 ≤ 64(KNOWN_MAX_PX.solo 同批登记);
   * 控件尺寸一改,派生值与判据同时动(禁手写魔数)。档名小写 = tiersIn 解析器契约。
   */
  solo: spec('w-12', '@min-stack:w-16', 64, 'fixed', 'text-right'),
} as const satisfies Record<string, ColumnSpec>

export type ColumnTier = keyof typeof COL

/**
 * **对齐契约的闭合位(LUTETIUM_V2 D7,令⑪)** —— 旧 `CENTER_EXEMPT_TIERS` /
 * `isCenterTier` **已物理退役**:水平居中作废后,「哪些档不吃居中」不再是一个
 * 集合问题(全档都不吃),留一张表就是留第二个事实源(LU-40 的同串双常量即此)。
 *
 * 判源链四轮(留痕,防再次读反):HOLMIUM 令⑩「台账全部居中」→ ERBIUM_V1 D1
 * 令①「一律左对齐」→ YTTERBIUM_V1 D8 令⑧「值重力居中」(把水平居中令牌
 * 容器变体挂进七档,并留下同串双常量 `CT_CENTER`/`COL_CENTER`)→
 * **LUTETIUM_V2 D7 令⑪「纵向重力居中 + 横向左对齐」(2026-10-15)**:居中令牌与
 * 两枚同串常量**一并物理退役**,七档回归缺省左贴;令⑪ 的「重力」= **纵向**
 * middle(基元 `ui/table/TableCell.vue` 的 `align-middle`),不是横向居中。
 *
 * 现契约 = **全档缺省左贴**,唯一非左贴在册豁免为:
 *  `COL.action` 的 `text-right` —— 行尾归位带(V38 版面通则,列内是纯图标,
 *  无文本方向语义)。**FERRUM_V1 D1 / ADR-FR-02**:`StackTable` 的 `alignEnd`
 *  opt-in 末列归位带（旧第二豁免）物理退役 —— 末列右缘锚定改由「尾带吸收」
 *  （富余余数 R 落末列）承担,ink 保持左贴。
 *
 * 门禁(`metrics.spec` 的「令⑪ 契约闭合」用例)按本表逐项断言:除在册豁免外,
 * 任何档的 `cls` 出现文本方向令牌即红 —— 「加回居中/右贴」不可能静默。
 */
export const RIGHT_ALIGNED_TIERS: readonly ColumnTier[] = ['action', 'solo']

/** 档位 → md 名义宽(px);预算断言的唯一取数口。 */
export const COL_MD_PX: Record<ColumnTier, number> = {
  check: COL.check.mdPx,
  datetime: COL.datetime.mdPx,
  date: COL.date.mdPx,
  name: COL.name.mdPx,
  model: COL.model.mdPx,
  ref: COL.ref.mdPx,
  text: COL.text.mdPx,
  endpoint: COL.endpoint.mdPx,
  ip: COL.ip.mdPx,
  num: COL.num.mdPx,
  metric: COL.metric.mdPx,
  badge: COL.badge.mdPx,
  state: COL.state.mdPx,
  visibility: COL.visibility.mdPx,
  label: COL.label.mdPx,
  action: COL.action.mdPx,
  solo: COL.solo.mdPx,
}

/**
 * 台账模型列固定 + 行首成败竖线归位(HOLMIUM_V1 D7/D4,第六十五次业主令④⑦)。
 *
 * 模型列置首并**宽档粘性**(`position: sticky left-0`,横滚宿主 = `Table.vue:11`
 * 的 `overflow-x-auto`):`bg-card` 遮挡横滚时从其下滚过的列内容(表卡底色语义
 * 令牌,亮/暗档双轨同源);`z-10` 保证粘性格高于其余格层叠(同层叠上下文内
 * z-10 > auto,不依赖 DOM 序)。容器变体限宽档 —— 卡片档堆叠布局中 sticky
 * 无横滚宿主语义,不得残留(AC-7d);代价 = 该列的表头与单元格**同串**共享
 * 本常量(`syncColumns` 的 th/td 同批写属性不冲突,`cellIndex` 定位天然兼容)。
 */
export const MODEL_STICKY_CLS =
  '@min-stack:sticky @min-stack:left-0 @min-stack:bg-card @min-stack:z-10'

/* ────────────────────────────────────────────────────────────────────────────
 * POLONIUM_V1 D3(第七十二次业主令②)→ **FERRUM_V1 D1(第八十次业主令①)改判**：
 * **档位分级登记 + 表宽下限单源**
 *
 * 判据底色不变：每一档必须**恰好**归入一类，留一枚未分类的档 = 门禁红
 * (`scripts/validation/column_slack.mjs`)，这就是 CG-03「零判据档」的结构性封口。
 *
 * v3 变更（ADR-FR-01）：声明宽降格为**截断上界** ⇒ 静态判据随之改判 ——
 *  * 「墨宽有界档」：上界必须与登记值域墨宽**证据一致**（`墨宽+内边距 ≤ 上界 ≤ 墨宽+slack`，
 *    上界无据放宽 = 让未登记的长值把列撑到无据宽度）；
 *  * 「截断档」：值域不可枚举 ⇒ 必须有截断载体（`fit:'flex'` ⇒ 业务面 `TruncatedText`）；
 *  * 「运行期实测档」（v2 的「几何档」豁免**取消**，审计 FR-03）：值墨宽运行期实测、
 *    上界仅为截断闸；不再豁免任何判据 —— 业主两处反例列恰在该类内。
 * ──────────────────────────────────────────────────────────────────────────── */

/** 内边距地板(上界必须 ≥ 墨宽 + 本条;`TableCell` 的 `p-2` 两侧合计 16px)。 */
export const COLUMN_PADDING_PX = 16

/** 截断上界与登记墨宽之间允许的证据余量(上界 − 墨宽 ≤ 本条;量级 = 一枚内边距 + 少量呼吸位)。 */
export const COLUMN_SLACK_PX = 56

/**
 * ① **墨宽有界档**：值域可枚举(单行、可穷举最长串)⇒ 截断上界必须
 * `≥ 墨宽 + 内边距`(上界不许裁掉登记值域)且 `≤ 墨宽 + COLUMN_SLACK_PX`(上界须有证据)。
 * 数值口径见 `KNOWN_MAX_PX` 的测量条件注(Inter 已载入 / 14px / tabular-nums);
 * `endpoint`/`ip` 取**典型值**墨宽(超长值走截断,故它们同时是截断档)。
 */
export const INK_BOUNDED_TIERS: Record<string, number> = {
  datetime: KNOWN_MAX_PX.datetime,
  date: KNOWN_MAX_PX.date,
  num: KNOWN_MAX_PX.num,
  check: KNOWN_MAX_PX.check,
  state: KNOWN_MAX_PX.state,
  action: KNOWN_MAX_PX.action,
  solo: KNOWN_MAX_PX.solo,
  /** 典型长端点串 144px(回退字体实测)× Inter 修正 1.10 = 158.4 */
  endpoint: 158.4,
  /** `203.0.113.244` 93.6px × Inter 修正 1.10 = 103.0 */
  ip: 103,
}

/**
 * ② **截断档**：值域不可枚举(用户数据/长文本/多值块)⇒ 契约 = 「截断 + Tooltip 看全」,
 * 上下界判据不适用;取而代之的判据 = 该档必须挂截断载体(`fit:'flex'` ⇒ 业务面
 * `TruncatedText`),由 `metrics.spec` 静态守。
 */
export const TRUNCATION_TIERS: readonly ColumnTier[] = ['name', 'ref', 'text', 'badge', 'label']

/**
 * ③ **运行期实测档**(v2 名「几何档」,FERRUM_V1 D1 取消其豁免):内容为**多值块/可枚举但
 * 运行期才可得**的值域,墨宽不是单一静态字符串 ⇒ 列宽由 `colWidth.ts` 值墨测量驱动,
 * 声明宽**仅为截断上界**(再不许当渲染目标 —— FR-02 病灶即此)。判据不再豁免:
 * e2e `j19`/`m01` 的内容墨距探针同样落在这两列上。
 */
export const RUNTIME_INK_TIERS: readonly ColumnTier[] = ['metric', 'model', 'visibility']

/**
 * 请求台账档位序（表头与表体同序）。
 *
 * **ZINC_V1 D2（第八十一次业主令②；ADR-ZN-02）**：`/billing` 的「方向」列退役
 * （方向是**行属性**，由 已退役的方向件 承载，不再占一整列）⇒ 两面回到
 * **同一份十列档位序**。旧形态（FERRUM D8 起）各持一条清单、其中 `BILLING_LEDGER_TIERS`
 * 多一枚 `badge`；两面既已同构，第二条清单就是**第二事实源**（同串双常量，审计 LU-40 同族）
 * ⇒ `BILLING_LEDGER_TIERS` **物理退役**，两页共用本清单。
 * 与页面模板的一致性由 `webui/src/lib/__tests__/metrics.spec.ts` 静态扫描对账
 * （禁「表宽常量与档位和各自漂移」—— CW-02 正是这么长出来的）。
 */
// **DUBNIUM_V1 D6(第一百零二次业主令⑥)改判**:列序 = 模型 / 用户(或Key) /
// 计价模式 / Token / 费用 / 延迟 / 推理强度 / 端点 / IP / 时间。
// **BARIUM_V1 D4(第一百零九次业主令 TG09)再改判**:模型与用户(或Key)之间插入
// 「状态」徽标列(badge 档)—— 状态用徽标(码+文案)表达,禁行背景色补语义
// (TERMS §25);十列 → 十一列闭集。
// **UNTRITRIUM 批3R(追加令②/Q7,2026-11-18)再改判**:「端点 + 出站端点」两列
// 合并为**单列「端点」双行**(入站 = 平台协议路径 / 出站 = 写侧真值
// `upstream_path`;base_url 语义退役 —— 商业机密)⇒ **十一列闭集**。
export const REQUEST_LEDGER_TIERS = [
  'model', 'badge', 'ref', 'label', 'metric', 'metric', 'metric', 'label', 'endpoint', 'ip', 'datetime',
] as const satisfies readonly ColumnTier[]

/**
 * `wide-scroll` 表宽下限 = **Σ 请求台账档位序的声明宽**（单一事实源）。
 * `StackTable` 的样式块只读本常量派生出的 CSS 变量，业务面与样式面都不得再写 px 魔数。
 */
export const REQUEST_LEDGER_MIN_PX = REQUEST_LEDGER_TIERS
  .reduce((sum, tier) => sum + COL_MD_PX[tier], 0)
