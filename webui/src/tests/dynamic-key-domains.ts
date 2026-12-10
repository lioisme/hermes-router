import { ALL_LANGS } from '../locales'
import zhDict from '../locales/zh'

/**
 * 拼键域唯一登记表(PALLADIUM_V1 D5 抽出;原住在 `i18n.spec.ts` 内)。
 *
 * 之所以必须是**共享模块**而不是某条 spec 的私有常量:本站对它有两处合法消费 ——
 *  ① 正向穷举(`i18n.spec.ts`:闭合值域逐值 × 全语种必须命中词条,防「加了值没加词」);
 *  ② 反向豁免(`locale-key-usage.spec.ts`:V82 孤儿键判据必须知道哪些键是**运行时拼出来**的,
 *     否则每一条拼键都会被误报成孤儿,逼人往白名单里塞东西 = 门禁腐化的开始)。
 * 一处登记、两处同吃;再加第三条判据时仍旧只读这份表(禁第二份名单)。
 *
 * 值域逐条注明**代码侧真值源**(类型联合或常量表)⇒ 真值源加了值而这里没加,
 * 由「逐值必命中键」臂当场红;新增拼键域而未登记,由扫描器臂红。
 */
export const DYNAMIC_KEY_DOMAINS: Array<[prefix: string, values: readonly string[]]> = [
  // RUTHERFORDIUM D4(RT-C10):平台账户流水 kind 闭集(真值源 = commerce
  // platform_wallet::PlatformEntryKind;迁移 2081 CHECK 同集)
  // UNTRIHEXIUM_V1 令⑩:platformAccount.walletKind 域退役(平台钱包卡「最近流水」
  // 块整删 = 唯一拼键位消失,五语词条同批删除;用户钱包 kind 词典住 WalletTransactionsTable)
  // UNTRIHEXIUM_V1 令⑩(2026-11-19):账本流水类型闭集(真值源 = ledger
  // types.rs::TxnType;迁移 4000 CHECK 同集)+ 科目类型五值闭集(4000 CHECK)
  ['platformAccount.platformTxnKind', ['topup', 'withdraw', 'usage_charge', 'producer_income', 'refund', 'adjustment']],
  ['platformAccount.accountType', ['asset', 'liability', 'equity', 'revenue', 'expense']],
  // 令②(第一百一十九次):公告三维闭集(真值源 = api/announcements.rs 常量表
  // CATEGORIES/LEVELS/PRESENTATIONS/AUDIENCES + 状态三态迁移 149 CHECK)
  ['announcement.status', ['draft', 'published', 'withdrawn']],
  ['announcement.level', ['normal', 'important', 'critical']],
  ['announcement.category', ['notice', 'maintenance', 'feature', 'security']],
  // 语种自称名(`SettingsPage.langOptions` 拼 `lang.${l}`)⇒ 漏一语 = 界面现裸键名
  ['lang', ALL_LANGS],
  // `api/types.ts::CycleCode`(+ 门户「未指派」档)
  // `pages/console/ConsoleSettingsPage.vue::SETTINGS_SECTIONS`
  // WO-164 令⑨:七分区(site/auth/api/inference/billing/data/legal)。
  ['consoleSettings.sections', ['site', 'auth', 'api', 'inference', 'billing', 'data', 'legal']],
  // FERRUM_V1 D3:旧 `vendorFieldKind` 拼键域随驱动表单(`vendorLabels.fieldKindLabel`)
  // 整链退役 —— 单驱动一元化后前端零厂商表单声明面。
  // `api/types.ts::BatchOp`
  ['batch', ['enable', 'disable', 'delete']],
  // MOSCOVIUM_V1 D5(WO-114 令②):进行时六态闭集(真值源 = core/routing
  // `InflightState`;TERMS §25 改判「不持久化、可呈现」)
  ['metrics.inflight', ['queued', 'matching', 'requesting', 'retrying', 'responding', 'settling']],
  // ZIRCONIUM_V1 D1:`shared::client::ClientKey` 闭集的**同源镜像**
  // (真值源 = rust/foundation/shared/src/client.rs;`clientName.spec.ts`
  // 另有 Rust↔词典双向对账臂,两处漂移必红)
  [
    'clients',
    // PLUMBUM_V1 D1(令⑩):值域 = lobe「应用」列表 19 键 + 两哨兵
    // (自建键 curl/python/claude-code/... 已随值域改建删除)。
    [
      'zai',
      'claudecode',
      'cursor',
      'roocode',
      'cline',
      'kilocode',
      'windsurf',
      'geminicli',
      'copilot',
      'opencode',
      'qoder',
      'openclaw',
      'cherrystudio',
      'openwebui',
      'dify',
      'trae',
      'sillytavern',
      'langchain',
      'poe',
      'other',
      'unknown',
    ],
  ],
  // 邮件场景三值(`verification.rs::CodePurpose` 的同源镜像)
  ['mailTemplates.purpose', ['register', 'rebind_email', 'password_reset']],
  // `api/types.ts::RoutingStrategy`
  // PRASEODYMIUM_V1(072):路由策略 kind 词表(+ least_inflight 新形态)——
  // 真值源 = 核心 RoutePolicyKind 注册表(平台模型两页按 `strategy.${kind}` 拼)。
  // FERRUM_V1 D3:凭证调度策略拼键域(`attemptPolicy.*`)随提供商编辑页退役删除。
  // WO-146 C-T5:+ least_cost(PriceBook sale 升序,并列回 SWRR)。
  ['strategy', ['priority_weight', 'weighted_round_robin', 'failover', 'random', 'least_inflight', 'least_cost']],
  // `api/types.ts::WalletTransactionDto['kind']`
  // FERRUM_V1 D3:值域随 IRIDIUM_V1 订阅退役收口(`subscription` 已从类型联合删除;
  // 旧域逐值臂会把退役值误报成缺键,故与真值源保持逐值等值)。
  ['wallet.kind', ['topup', 'adjust', 'usage', 'producer_income', 'withdraw', 'redeem']],
  // FERRUM_V1 D7:提现状态机(`api/types.ts::WithdrawalStatus`;用户面 / 管理面各一套词条)
  ['payment.withdrawalStatus', ['requested', 'paid', 'rejected']],
  // `api/types.ts` 兑换码 status(`'unused' | 'used' | 'inactive'`)
  ['redeemCodes.status', ['unused', 'used', 'inactive']],
  // `components/console/MailOutboxCard.vue::FILTERS`(= 仓储闭集 STATUSES + 「全部」档)
  ['mailHub.outboxFilter', ['all', 'queued', 'sent', 'dead']],
  // `api/types.ts::MailOutboxRow['status']`(TUNGSTEN outbox 三态,闭集)
  ['mailHub.outboxStatus', ['queued', 'sent', 'dead']],
  // `ActivityHeatmap.vue::WEEKDAY_TICKS`(星期轴只标 1/3/5)
  ['usageHub', ['weekday1', 'weekday3', 'weekday5']],
  // 后端稳定码全集(键名即码;逐语种键集对账另有专臂)
  ['payment.status', ['pending', 'paid', 'settled', 'expired', 'canceled', 'failed']],
  // WO-156 D9:UA 策略四值闭集(实例配置表单按驱动支持集渲染)
  ['provider.uaStrategy', ['built_in', 'passthrough', 'gateway_default', 'custom']],
  ['payment.tab', ['providers', 'orders', 'attempts']],
  ['errCodes', Object.keys((zhDict as { errCodes: Record<string, string> }).errCodes)],
]

/**
 * 值域**开放**的拼键域:键名后半段来自服务端声明(驱动 `form_schema` / OAuth `config_fields`),
 * 编译期无法穷举 ⇒ 不参与 i18n 的「逐值必命中」正向臂,只参与 V82 的反向豁免。
 * 每条注明真值源;真值源整族消失时,孤儿键门禁会把该域成员照出来(登记不等于永久免检)。
 */
export const OPEN_DYNAMIC_KEY_PREFIXES: string[] = [
  // BARIUM_V1 D4(TG09/TERMS §25):状态徽标文案按**落定 HTTP 码**拼键
  // (`metrics.callStatus.c${http_status}`;闭集键 c400…c504 + ok/failed/unknown/
  // streamInterrupted 直取)。真值源 = 后端 `GatewayError.status` 落定码 +
  // TERMS §25 键面闭集;`status.spec.ts` 徽标单源矩阵逐键消费。
  'metrics.callStatus.c',
  // COBALT_V1 D11:驱动文案的多语声明已迁入**驱动自带** `i18n.json`(经
  // `/api/v1/admin/vendors` 下发),前端不再有以厂商名为键的词典 ⇒ 旧 `vendorForm.` /
  // `vendorI18n.*.` 开放域整体退役(`CT-11b` 臂禁回潮)。
  // `api/platform/oauth.rs` 下发的 `config_fields` + `GATE_CONFIG_FIELDS` 字段 id
  'oauth.fields.',
  'oauth.gateFields.',
  // WO-165 令②⑥:营销驱动 manifest 的标签键(服务端声明;五语齐备由
  // `marketing_driver_i18n.mjs` 门禁校验,本表只做拼键豁免)。
  'marketing.driver.',
  'marketing.gate.',
  'marketing.field.',
]

/** 仅取前缀集,供反向豁免消费(同一份表,零第二事实源)。 */
export const DYNAMIC_KEY_PREFIXES: string[] = [
  ...DYNAMIC_KEY_DOMAINS.map(([p]) => `${p}.`),
  ...OPEN_DYNAMIC_KEY_PREFIXES,
]
