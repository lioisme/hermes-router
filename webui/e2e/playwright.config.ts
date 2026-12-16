import { defineConfig, devices } from '@playwright/test'
import { readFileSync, existsSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { dirname, join } from 'node:path'

/**
 * T9(Phase B)Playwright 配置。
 *
 * * baseURL 来自引导器拉起的**真实网关**(临时库 + 随机端口 + mock 上游),
 *   入口是 `npm run test:e2e`(wrapper 先起网关再跑 Playwright);
 * * 三角色 storage state(anon/user/admin)由引导器导出到 `e2e/.state/`,
 *   与 webui 的 localStorage 键(`hermes-router:access` / `hermes-router:refresh`)单源;
 * * 失败即留 trace / screenshot / video(证据归档);
 * * `workers: 4` 并行旅程(旅程内实体唯一命名,避免跨用例串扰)。
 */
const here = dirname(fileURLToPath(import.meta.url))
const stateDir = join(here, '.state')
const envFile = join(stateDir, 'env.json')

// 引导器缺失时退化为占位 baseURL:测试会以「连接失败」快速失败并给出可读信号,
// 而非在配置求值期抛错(配置先于 globalSetup 求值)。
const base: string = existsSync(envFile)
  ? (JSON.parse(readFileSync(envFile, 'utf8')) as { base: string }).base
  : 'http://127.0.0.1:1'

const project = (name: string, state: string, match: RegExp) => ({
  name,
  use: { ...devices['Desktop Chrome'], storageState: join(stateDir, state) },
  testMatch: match,
})

/** 视口专项 project(视觉基线/i18n 复用 anon state;旅程内 loginAs 切换角色)。 */
const viewportProject = (name: string, match: RegExp, viewport: { width: number, height: number }) => ({
  name,
  use: {
    ...devices['Desktop Chrome'],
    storageState: join(stateDir, 'anon.json'),
    viewport,
    deviceScaleFactor: 1,
    reducedMotion: 'reduce' as const,
  },
  testMatch: match,
})

/**
 * 触摸 project(OBSIDIAN_V2 D9/D11;业主要求⑪「Tooltip 有些地方移动端无法调出」):
 * 真触屏设备(`hasTouch` + 移动视口)是这条判据的**唯一**可自动化形态 ——
 * 桌面鼠标 project 无论怎么写都测不到「触摸无 hover」这一层(reka 的
 * TooltipTrigger 对 `pointerType === 'touch'` 直接 return)。
 */
const touchProject = (name: string, match: RegExp, state: string, device = devices['Pixel 7']) => ({
  name,
  use: { ...device, storageState: join(stateDir, state) },
  testMatch: match,
})

export default defineConfig({
  testDir: './journeys',
  // E2E_SKIP_PERF=1 ⇒ 让帧预算 lane 退出并发矩阵,改由独占 lane 跑
  // (4 worker 争 CPU 会把同一实现的 82ms 抬到 262ms = 判据在测邻居;CI 两条 lane 各跑一次)
  testIgnore: process.env.E2E_SKIP_PERF ? /p01-perf-budget/ : undefined,
  fullyParallel: false,
  workers: 4,
  // 多数实体按旅程唯一命名，但少数旅程会改**全局**设置（注册/邀请/公开面/容量），
  // 4 worker 并行时另一条旅程可能短暂读到中间态。CI 允许一次重跑吸收该跨文件
  // 时序；判据、超时与断言不降级，本地保持 0 次以便暴露真实缺陷。
  retries: process.env.CI ? 1 : 0,
  timeout: 45_000,
  expect: { timeout: 8_000 },
  reporter: [['list'], ['json', { outputFile: '.state/report.json' }]],
  use: {
    baseURL: base,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
    video: 'retain-on-failure',
    viewport: { width: 1440, height: 900 },
    locale: 'zh-CN',
    actionTimeout: 10_000,
  },
  projects: [
    project('anon', 'anon.json', /j0[1-3]-.*\.spec\.ts/),
    // TECHNETIUM_V1:j28 排行榜必须跑在**普通用户**态(「所有用户可见」的判据本体)
    project('user', 'user.json', /j0[4-9]-.*\.spec\.ts|j1[0-2]-.*\.spec\.ts|j28-.*\.spec\.ts/),
    project('admin', 'admin.json', /j1[3-8]-.*\.spec\.ts/),
    // T9 §4 视觉基线:桌面 1440×900 + 移动 375×812(同一 spec,快照名随 {projectName} 分列)
    viewportProject('visual-desktop', /v0[12]-.*\.spec\.ts/, { width: 1440, height: 900 }),
    viewportProject('visual-mobile', /v0[12]-.*\.spec\.ts/, { width: 375, height: 812 }),
    // T9 §4 i18n 矩阵:zh/en/ja/ko × J1/J2(anon 面)
    viewportProject('i18n', /i01-.*\.spec\.ts/, { width: 1440, height: 900 }),
    // T9 §3 UI 压测:仅在 E2E_STRESS=1 时执行(spec 内部 test.skip 兜底)
    project('stress', 'anon.json', /s0[12]-.*\.spec\.ts/),
    // HORIZON D13:m01 移动矩阵(admin 路由矩阵)· v03 图标(anon + loginAs 切角色)
    // · j19/j20 账单列契约与吐司覆盖(user 域)
    project('m01', 'admin.json', /m01-.*\.spec\.ts/),
    // VANADIUM D3(V113)瞬态首帧判据:LUTETIUM D5 销 V2-04 —— 此前零 project 覆盖
    // = CI 不可达孤儿测试。anon 态起(与 v03/b01 同法,页内 loginAs 切 admin)。
    project('m02', 'anon.json', /m02-.*\.spec\.ts/),
    // OPAL_V1 D4(第四十三次业主后令④):公开门户首页 —— 匿名面四态
    // (开 + 匿名 200 / 关 + 匿名守卫重定向 / 开 + 已登录「进入控制台」/ 五语);
    // 已登录腿 spec 内 loginAs 切换(与 v03/b01/m02 同法)。
    project('j31', 'anon.json', /j31-.*\.spec\.ts/),
    // OPAL_V1 D11(第四十三次业主后令⑪):客户端白名单管理 ——
    // CRUD + restore 幂等 + 启停生效(admin 态,AC-11)
    project('j32', 'admin.json', /j32-.*\.spec\.ts/),
    // RADON_V1 D9:实例/凭证 IA 六页(管理端 + 用户端;旅程内 loginAs 切换角色)
    project('j37', 'admin.json', /j37-.*\.spec\.ts/),
    // CALIFORNIUM_V1 D1/D2/D3(第九十五次业主令):部署角色徽章/三面横向导航/
    // 实例模型元数据位 + 「获取模型列表」词面(admin 态)
    project('c01', 'admin.json', /c01-.*\.spec\.ts/),
    // EINSTEINIUM_V1 D1–D4(第九十六次业主令②③④):匿名公共面 / 固定框架 /
    // 零横滚 / 活跃度一体呈现(anon 态起,页内 loginAs 切 user)
    project('c02', 'anon.json', /c02-.*\.spec\.ts/),
    // AMERICIUM_V1 D9:明文 HTTP 凭证 UI 提交(非安全上下文 randomUUID 缺失)
    project('j40', 'user.json', /j40-.*\.spec\.ts/),
    // AMERICIUM_V1 D1:热图自适应几何(375/768/1440)
    project('m03', 'user.json', /m03-.*\.spec\.ts/),
    // MENDELEVIUM_V1 D8(MD-27/MD-G1):八板块慢网一体呈现首帧(admin 态起,页内 loginAs)
    project('m04', 'admin.json', /m04-.*\.spec\.ts/),
    // NOBELIUM_V1 D8(AC-40):移动端八面列表契约(375×812;真网关注入一条调用供账单/用量行)
    project('m05', 'admin.json', /m05-.*\.spec\.ts/),
    // MENDELEVIUM_V1 D8(MD-G2):账单两向(生产者 = 凭证提交者;收购价入账)—— 旧件长期 skip 且零 project 覆盖
    project('j38', 'user.json', /j38-.*\.spec\.ts/),
    // MAGNESIUM_V1 D5/D6:用户域分析旅程 + 移动排版全量矩阵(admin 态可达全路由)
    project('j70', 'admin.json', /j70-.*\.spec\.ts/),
    project('m06', 'admin.json', /m06-.*\.spec\.ts/),
    project('v03', 'anon.json', /v03-.*\.spec\.ts/),
    project('j19-20', 'user.json', /j19-.*\.spec\.ts|j20-.*\.spec\.ts/),
    // HORIZON D12(STK-07):axe 可访问性冒烟(admin 态,覆盖表格/图表/表单三域)
    project('a01', 'admin.json', /a01-.*\.spec\.ts/),
    // OBSIDIAN_V2 D6/D11(要求⑧):同屏重复文本探针(admin 态可及全部在册路由)
    // FULLVALIDATION_V1 D1(第七十三次业主令附加现象):d02 页面异常全量归零
    // (同一 admin 态全路由扫描面;两件同源,故共用 project)
    project('d01', 'admin.json', /d0[12]-.*\.spec\.ts/),
    // OBSIDIAN_V2 D4/D11(要求⑥):品牌名首帧与零兜底(匿名页 + 管理端改配置)
    project('b01', 'anon.json', /b01-.*\.spec\.ts/),
    // OBSIDIAN_V2 要求⑪:触屏浮层可达性(唯一能证伪「hover-only Tooltip」的 project)
    touchProject('touch', /t01-.*\.spec\.ts/, 'user.json'),
    // STRATUM_V1 D1(要求①):模态关闭焦点归还不得滚页(user 域 /keys 两条例程)
    // 注:命名不能用 `s01`(已被 stress project 的 /s0[12]-/ 占用且默认 skip)
    // CAESIUM_V1 D8(要求⑧):f02 框架与首帧稳定并入同一 project(admin 态可达管理路由)
    // STACK_V1 DM-01/02:f03 主题三态与 UA 面色调同批(user 态即可,页内 loginAs 切角色)
    // PALLADIUM_V1 D3(要求③)f04 在用环单载体 + D6(要求⑤)f05 页面零状态并入同批
    // (两者都必须真浏览器:jsdom 不加载本站样式表,也不产生真实滚动几何)
    project('f01-02', 'user.json', /f0[1-5]-.*\.spec\.ts/),
    // CHROMA_V1 D6(要求⑥):界面零代码形状文本;j21 OAuth 浏览/编辑分离同批注册
    // IRIDIUM D6/D8(要求⑥⑧):j23 弹层零横滑 + 卡头控件固有宽并入同批(admin 态可达全路由)
    // CAESIUM D4/D6/D13/D14(要求④⑥⑬⑭):计划独立页 / 模型列表同构 / 接入卡单行 / 侧栏三态
    project('j21-26', 'admin.json', /j2[1-6]-.*\.spec\.ts/),
    // BISMUTH_V1 批次三:支付网关端到端(用户态腿由 spec 内 `loginAs` 取得,
    // 与 v03/b01 同法;管理台账腿需要 admin 态 ⇒ 缺省 storage state 取 admin)
    project('j27', 'admin.json', /j27-.*\.spec\.ts/),
    // 历史任务书 D3(销 O-04):最后一条可服务腿的知情放行通路(admin 态)
    project('j29', 'admin.json', /j29-.*\.spec\.ts/),
    // SILICON_V1(第四十二次业主后令):呈现终局判据 —— AC-3 悬停与区间解耦 /
    // AC-7 流动墙两轨反向 / AC-9 服务地址收编 / AC-10 邀请链接纵排。
    // 取 admin 态:四条例程中三条要管理台路由(设置分区/侧栏),一条要邀请页(全角色可见)。
    project('j30', 'admin.json', /j30-.*\.spec\.ts/),
    // CHROMA_V1 D7/D8(要求⑦⑧):品牌令牌与徽标文件在真渲染上的判据
    project('v04', 'admin.json', /v04-.*\.spec\.ts/),
    // NICKEL_V1 D1/D7(第四十八次业主后令①⑦):管理导航注册表端到端
    // (三枚点名功能常驻侧栏 + 管理总览页零手写 + 排行榜页零管理入口)
    project('j33', 'admin.json', /j33-.*\.spec\.ts/),
    // OSMIUM_V1 D1(业主要求①):帧预算判据。刻意**不**开 reducedMotion ——
    // 侧栏宽度过渡本身就是被测成本(`prefers-reduced-motion` 会把它抹平,判据当场空转)。
    project('p01', 'admin.json', /p01-.*\.spec\.ts/),
    // YTTERBIUM_V1 D5/D7(第六十八次业主令⑤⑦):价格同步管理 + 支付通道 CRUD/始终可删
    // (admin 态;两 journey 均需管理台路由,AC-08/AC-14/AC-15)。
    project('j34-35', 'admin.json', /j3[45]-.*\.spec\.ts/),
    // FERRUM_V1 D12(第八十次业主令;AC-13/AC-26/AC-27/AC-30):三条新旅程 ——
    // 模型托管全链(接入→登记→对接→对端调用出生产腿)/ 提现(申请→负控→打款→paid)
    // / 账单两向(消费模型 vs 生产模型)。取 admin 态起(提现打款与 VM 播种需 admin;
    // 用户腿由 spec 内 `loginAs` 取得,与 v03/b01/j27 同法)。
    project('j36-38', 'admin.json', /j3[678]-.*\.spec\.ts/),
    // ZINC_V1 D7（第八十一次业主令⑦；ADR-ZN-06）：Appbar 账号位与菜单形态四态。
    // 取 **anon** 态起（匿名四页要断言「无账号位 + 两口在位」），已登录腿由 spec 内
    // `loginAs` 切换（与 j31/v03/m02 同法）—— 若取 admin 态,匿名臂当场失效。
    project('j39', 'anon.json', /j39-.*\.spec\.ts/),
    // WO-111 G12(令⑳):明文 HTTP 复制兜底轨真浏览器回归 —— addInitScript 删
    // `navigator.clipboard` 模拟非安全上下文(user 态;本人页 UUID 复制钮)。
    project('j41', 'user.json', /j41-.*\.spec\.ts/),
    // WO-111 G9-T1(令⑬):用户信息页 `/id/{username}` 双轨 URL(按名解析/
    // 本人快照/404 语义;admin 态,解析面仅管理域)。
    project('j42', 'admin.json', /j42-.*\.spec\.ts/),
    // S05/G6:容量配置GUI、本人快照与真实网关SSE占槽(隔离mock gate)。
    project('j43', 'admin.json', /j43-.*\.spec\.ts/),
    // BROMINE_V1 D10/D1/D2（第八十二次业主令①③④⑨）：表格控件几何 + Tab 同界面语义。
    project('t04', 'admin.json', /t04-.*\.spec\.ts/),
    project('t05', 'admin.json', /t05-.*\.spec\.ts/),
    // WO-154 令⑤:编辑表单预填(平台模型策略控件非空 + 退役字段零命中;admin 态)
    project('j45', 'admin.json', /j45-.*\.spec\.ts/),
    // WO-162 令①③:奖励中心(管理员建卡/建任务 → 用户面可见;admin 态起,页内 loginAs)
    project('j46', 'admin.json', /j46-.*\.spec\.ts/),
    // 2026-12-12 业主令①⑨:列表骨架统一几何(admin 态)。
    project('j47', 'admin.json', /j47-.*\.spec\.ts/),
    // 2026-12-13 业主令⑨:用户会话列表/当前标记(user 态)。
    project('j48', 'user.json', /j48-.*\.spec\.ts/),
  ],
})
