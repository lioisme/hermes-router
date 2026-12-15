/**
 * OPAL_V1 D3(第四十三次业主后令③):业务件目录注册表(组件工厂契约 · 制度)。
 *
 * 为什么单独成模块:分层契约(S5「业务呈现 = ui 基元组合」)已锁**组合方式**,
 * 但缺「页面只经目录 import」这道机械护栏 —— 目录未登记件 = 本模块无对应导出
 * = **编译期失败**(比任务书字面「编译告警」更硬,登记在册);新增业务件只动
 * 自身文件与这里两行(导出 + 清单),"零散路径 import 新件"由 OP-04 审计臂禁回潮。
 *
 * 与 POOL_KEYS 同范式:`BUSINESS_COMPONENTS` 键集即契约 —— 对账 spec
 * (`lib/__tests__/components.spec.ts`)逐条核「清单 ↔ `components/app/*.vue`
 * 文件系统 1:1」与「每件 ≥1 消费点(零孤儿)」,键名/路径漂移当场红。
 *
 * ⚠ 编排序:导出序 = 字母序(与 `ls` 同源,对账 spec 同序比较,防手排错位);
 * type 导出(StatItem)是页面的类型消费面(StatCards 泛型),随件走目录。
 * 重件(图表分析面板)可走 `defineAsyncComponent` 出厂 —— 路由 chunk 不得被
 * 未打开 Tab 的图表引擎连根拉进首屏闭包(IC-03/帧预算)。
 */

import { defineAsyncComponent } from 'vue'
import UsersAnalyticsSkeletonComponent from '@/components/console/UsersAnalyticsSkeleton.vue'

export { default as ActivityCard } from '@/components/app/ActivityCard.vue'
export { default as ActivityTasksDialog } from '@/components/app/ActivityTasksDialog.vue'
export { default as ActivityHeatmap } from '@/components/app/ActivityHeatmap.vue'
export { default as AmountPair } from '@/components/app/AmountPair.vue'
export { default as AppTooltip } from '@/components/app/AppTooltip.vue'
// UNQUADUNIUM_V1 令②③:全站提示/图标钮工厂(HintIcon = 指标口径;TooltipIconButton = 图标动作)
export { default as HintIcon } from '@/components/app/HintIcon.vue'
export { default as FilterBar } from '@/components/app/FilterBar.vue'
export { default as FilterSelect } from '@/components/app/FilterSelect.vue'
export { default as TooltipIconButton } from '@/components/app/TooltipIconButton.vue'
export { default as BarChart } from '@/components/app/BarChart.vue'
export { default as BatchToolbar } from '@/components/app/BatchToolbar.vue'
// UNTRITRIUM 批5(O-99 根修):批量勾选行内框 —— 选择态键级响应式组件内自取,父行 v-memo 免选择依赖
export { default as BatchRowCheckbox } from '@/components/app/BatchRowCheckbox.vue'
export { default as BrandIcon } from '@/components/app/BrandIcon.vue'
export { default as CapacityStatus } from '@/components/app/CapacityStatus.vue'
export { default as CardSkeleton } from '@/components/app/CardSkeleton.vue'
export { default as ChartCard } from '@/components/app/ChartCard.vue'
export { default as ChartViewport } from '@/components/app/ChartViewport.vue'
export { default as CodeText } from '@/components/app/CodeText.vue'
export { default as ConfirmHost } from '@/components/app/ConfirmHost.vue'
export { default as CopyButton } from '@/components/app/CopyButton.vue'
export { default as CopyableValue } from '@/components/app/CopyableValue.vue'
export { default as DatePicker } from '@/components/app/DatePicker.vue'
export { default as DateRangePicker } from '@/components/app/DateRangePicker.vue'
// WO-164 令③:调试模式(开关/阈值/用量/报文列表与详情)
export { default as DebugCaptureCard } from '@/components/console/DebugCaptureCard.vue'
// THORIUM D6(令⑤):自绘取色器(唯一实现;原生 type=color 禁令不动)
export { default as DriverConfigForm } from '@/components/app/DriverConfigForm.vue'
export { default as DriverIcon } from '@/components/app/DriverIcon.vue'
export { default as DriverWebsiteLink } from '@/components/app/DriverWebsiteLink.vue'
export { default as EndpointPoolField } from '@/components/app/EndpointPoolField.vue'
export { default as EcosystemMarquee } from '@/components/app/EcosystemMarquee.vue'
export { default as EmailVerificationBadge } from '@/components/app/EmailVerificationBadge.vue'
export { default as HealthBadge } from '@/components/app/HealthBadge.vue'
export { default as HScroll } from '@/components/app/HScroll.vue'
export { default as IdentificationPanel } from '@/components/app/IdentificationPanel.vue'
export { default as IdentityIcon } from '@/components/app/IdentityIcon.vue'
export { default as KeyPlaintextDialog } from '@/components/app/KeyPlaintextDialog.vue'
export { default as KvGroup } from '@/components/app/KvGroup.vue'
export { default as KvRow } from '@/components/app/KvRow.vue'
export { default as LoadingButton } from '@/components/app/LoadingButton.vue'
export { default as PaymentOrderPanel } from '@/components/app/PaymentOrderPanel.vue'
export { default as LatencyCell } from '@/components/app/LatencyCell.vue'
// WO-164 令⑦:隐私政策/服务条款共用呈现件
export { default as LegalDocument } from '@/components/app/LegalDocument.vue'
export { default as LegalSettingsCard } from '@/components/console/LegalSettingsCard.vue'
// WO-165 令②⑥⑪:营销条件编辑器/事实行(manifest 驱动,零 kind 分支)
export { default as MarketingConditionEditor } from '@/components/app/MarketingConditionEditor.vue'
export { default as MarketingConditionSummary } from '@/components/app/MarketingConditionSummary.vue'
export { default as LoadingOverlay } from '@/components/app/LoadingOverlay.vue'
export { default as MetricTwoLine } from '@/components/app/MetricTwoLine.vue'
export { default as MobileCard } from '@/components/app/MobileCard.vue'
export { default as MobileCardField } from '@/components/app/MobileCardField.vue'
export { default as MobileCardList } from '@/components/app/MobileCardList.vue'
export { default as ModelCallsCard } from '@/components/app/ModelCallsCard.vue'
export { default as ModelIcon } from '@/components/app/ModelIcon.vue'
export { default as MultiSelectCombobox } from '@/components/app/MultiSelectCombobox.vue'
export { default as NumberInput } from '@/components/app/NumberInput.vue'
export { default as PageHeader } from '@/components/app/PageHeader.vue'
export { default as PagerBar } from '@/components/app/PagerBar.vue'
export { default as PaymentOrdersCard } from '@/components/app/PaymentOrdersCard.vue'
export { default as PasswordInput } from '@/components/app/PasswordInput.vue'
// UNQUADQUADIUM 令⑥:扇形统计组合件(VisDonut 薄装配;逐扇数据图例内嵌)
export { default as PieChart } from '@/components/app/PieChart.vue'
export { default as MailDomainPie } from '@/components/app/MailDomainPie.vue'
export { default as PriceCell } from '@/components/app/PriceCell.vue'
export { default as PricingModeBadge } from '@/components/app/PricingModeBadge.vue'
export { default as ProviderConfigForm } from '@/components/app/ProviderConfigForm.vue'
export { default as ProviderCredentialsPanel } from '@/components/app/ProviderCredentialsPanel.vue'
export { default as QrCode } from '@/components/app/QrCode.vue'
// WO-162(令③):额度卡列表(用户面「我的额度卡」与管理面「已发卡」同件同款)
export { default as QuotaCardsTable } from '@/components/app/QuotaCardsTable.vue'
export { default as RangeToggle } from '@/components/app/RangeToggle.vue'
export { default as RankingBoard } from '@/components/app/RankingBoard.vue'
export { default as RowActions } from '@/components/app/RowActions.vue'
export { default as SearchInput } from '@/components/app/SearchInput.vue'
export { default as SecretTextarea } from '@/components/app/SecretTextarea.vue'
export { default as SettingsSwitchRow } from '@/components/app/SettingsSwitchRow.vue'
export { default as StackTable } from '@/components/app/StackTable.vue'
export { default as TablePanelSkeleton } from '@/components/app/TablePanelSkeleton.vue'
export { default as StatusSwitchCell } from '@/components/app/StatusSwitchCell.vue'
export { default as VisibilityCell } from '@/components/app/VisibilityCell.vue'
export { default as UsageDailyTable } from '@/components/app/UsageDailyTable.vue'
export { default as StatCards } from '@/components/app/StatCards.vue'
export { default as TokenUsageCell } from '@/components/app/TokenUsageCell.vue'
export { default as TrendChart } from '@/components/app/TrendChart.vue'
export { default as TrendMetricMenu } from '@/components/app/TrendMetricMenu.vue'
export { default as TrendSeriesLegend } from '@/components/app/TrendSeriesLegend.vue'
export { default as ModelTrendLegend } from '@/components/app/ModelTrendLegend.vue'
export { default as TruncatedText } from '@/components/app/TruncatedText.vue'
export { default as UptimeBars } from '@/components/app/UptimeBars.vue'
export { default as UsageTrendCard } from '@/components/app/UsageTrendCard.vue'
export { default as UpstreamModelsPanel } from '@/components/app/UpstreamModelsPanel.vue'
export { default as UpstreamOAuthFlowPanel } from '@/components/app/UpstreamOAuthFlowPanel.vue'
export { default as UsageTrendPanel } from '@/components/app/UsageTrendPanel.vue'
export { default as UserKeyCell } from '@/components/app/UserKeyCell.vue'
// UNTRITRIUM 批2 B2(令③):统一钱包流水表 —— 管理面(交易流水 Tab)与用户面(钱包页)同件同款
export { default as WalletTransactionsTable } from '@/components/app/WalletTransactionsTable.vue'
// IODINE_V1 D8（令⑦）：console / account 业务件全部入厂（页面唯一入口）
// ACTINIUM_V1 D7：驱动卡住管理域目录（`components/console/`）—— RSH 判据 NK-07a
// 禁 `components/app/**` 出现 `/console` 字面量（用户/公共域零管理入口）。
export { default as DriverCard } from '@/components/console/DriverCard.vue'
export { default as DataMaintenanceCard } from '@/components/console/DataMaintenanceCard.vue'
export { default as ErrorRegistryCard } from '@/components/console/ErrorRegistryCard.vue'
// WO-162(令⑤):公共页脚配置(系统设置「品牌」分区)
export { default as FooterSettingsCard } from '@/components/console/FooterSettingsCard.vue'
export { default as IngressLinesCard } from '@/components/console/IngressLinesCard.vue'
export { default as InviteRelationsPanel } from '@/components/console/InviteRelationsPanel.vue'
export { default as MailOutboxCard } from '@/components/console/MailOutboxCard.vue'
export { default as MailPolicyCard } from '@/components/console/MailPolicyCard.vue'
export { default as MailSendersCard } from '@/components/console/MailSendersCard.vue'
export { default as MailDomainDistributionCard } from '@/components/console/MailDomainDistributionCard.vue'
// T6(2026-12-15 令⑥):分析面板的 chunk 期骨架(defineAsyncComponent loadingComponent)
export { UsersAnalyticsSkeletonComponent as UsersAnalyticsSkeleton }
// MAGNESIUM_V1 D5(业主令⑤):用户域数据分析(增长/活跃/邮箱/第三方)。
// 异步出厂:仅打开「数据分析」Tab 才加载图表引擎闭包(路由 chunk 保持轻)。
// T6:loadingComponent 让动态 import 期间立即出同形骨架,消除空白等待。
export const UsersAnalyticsPanel = defineAsyncComponent({
  loader: () => import('@/components/console/UsersAnalyticsPanel.vue'),
  loadingComponent: UsersAnalyticsSkeletonComponent,
  delay: 0,
})
export { default as ModelMetadataSyncCard } from '@/components/console/ModelMetadataSyncCard.vue'
export { default as ModelSyncCard } from '@/components/console/ModelSyncCard.vue'
export { default as BillingHoldCard } from '@/components/console/BillingHoldCard.vue'
export { default as CommunityGroupsCard } from '@/components/console/CommunityGroupsCard.vue'
export { default as PaymentSettingsCard } from '@/components/console/PaymentSettingsCard.vue'
export { default as PlatformModelsPanel } from '@/components/console/PlatformModelsPanel.vue'
export { default as TagLibraryDialog } from '@/components/console/TagLibraryDialog.vue'
// UNTRINILIUM_V1 D3(令⑤)建;UNTRITRIUM 批2 Q2 改名:平台账户「交易流水」Tab 面板(独立业务件;kind 呈现
// 单源 walletKind 留在本件,平台账户页保持 ledger 域纯度 = money-delta 判据)
export { default as WalletLedgerPanel } from '@/components/console/WalletLedgerPanel.vue'
export { default as ProfileEditHost } from '@/components/account/ProfileEditHost.vue'
export { default as ProtocolsCard } from '@/components/console/ProtocolsCard.vue'
export { default as ReservedUsernamesCard } from '@/components/console/ReservedUsernamesCard.vue'
export { default as SettingsGroup } from '@/components/console/SettingsGroup.vue'
export { default as UsersPanel } from '@/components/console/UsersPanel.vue'
// RUTHERFORDIUM D2(RT-B1,令②):OAuth 域呈现件入厂第四域 —— 物理留 `components/oauth/`
// (FORGE_V1 D8 域闭包:域 api/pending/composables 仍在 `@/oauth`),注册/消费/门禁
// 与三域同律;深路径直引由宪审 RT-B1a 禁回潮。
export { default as OAuthButtonGroup } from '@/components/oauth/OAuthButtonGroup.vue'
export { default as OAuthIdentitiesCard } from '@/components/oauth/OAuthIdentitiesCard.vue'
export { default as OAuthProviderIcon } from '@/components/oauth/OAuthProviderIcon.vue'
export { default as OAuthProvidersCard } from '@/components/oauth/OAuthProvidersCard.vue'
export { default as TelegramLoginWidget } from '@/components/oauth/TelegramLoginWidget.vue'
export type { StatItem } from '@/components/app/StatCards.vue'

/** 名 → 相对路径(`src/` 起;对账 spec 与文件系统 1:1 互证)。 */
export const BUSINESS_COMPONENTS: Record<string, string> = {
  ActivityCard: 'components/app/ActivityCard.vue',
  ActivityTasksDialog: 'components/app/ActivityTasksDialog.vue',
  ActivityHeatmap: 'components/app/ActivityHeatmap.vue',
  AmountPair: 'components/app/AmountPair.vue',
  AppTooltip: 'components/app/AppTooltip.vue',
  FilterBar: 'components/app/FilterBar.vue',
  FilterSelect: 'components/app/FilterSelect.vue',
  HintIcon: 'components/app/HintIcon.vue',
  TooltipIconButton: 'components/app/TooltipIconButton.vue',
  BarChart: 'components/app/BarChart.vue',
  BatchToolbar: 'components/app/BatchToolbar.vue',
  BatchRowCheckbox: 'components/app/BatchRowCheckbox.vue',
  TelegramLoginWidget: 'components/oauth/TelegramLoginWidget.vue',
  BrandIcon: 'components/app/BrandIcon.vue',
  CapacityStatus: 'components/app/CapacityStatus.vue',
  CardSkeleton: 'components/app/CardSkeleton.vue',
  ChartCard: 'components/app/ChartCard.vue',
  ChartViewport: 'components/app/ChartViewport.vue',
  CodeText: 'components/app/CodeText.vue',
  ConfirmHost: 'components/app/ConfirmHost.vue',
  CopyButton: 'components/app/CopyButton.vue',
  CopyableValue: 'components/app/CopyableValue.vue',
  DatePicker: 'components/app/DatePicker.vue',
  DateRangePicker: 'components/app/DateRangePicker.vue',
  DebugCaptureCard: 'components/console/DebugCaptureCard.vue',
  DriverCard: 'components/console/DriverCard.vue',
  DriverConfigForm: 'components/app/DriverConfigForm.vue',
  DriverIcon: 'components/app/DriverIcon.vue',
  EndpointPoolField: 'components/app/EndpointPoolField.vue',
  EcosystemMarquee: 'components/app/EcosystemMarquee.vue',
  EmailVerificationBadge: 'components/app/EmailVerificationBadge.vue',
  HealthBadge: 'components/app/HealthBadge.vue',
  HScroll: 'components/app/HScroll.vue',
  IdentificationPanel: 'components/app/IdentificationPanel.vue',
  IdentityIcon: 'components/app/IdentityIcon.vue',
  KeyPlaintextDialog: 'components/app/KeyPlaintextDialog.vue',
  KvGroup: 'components/app/KvGroup.vue',
  KvRow: 'components/app/KvRow.vue',
  LoadingButton: 'components/app/LoadingButton.vue',
  PaymentOrderPanel: 'components/app/PaymentOrderPanel.vue',
  LatencyCell: 'components/app/LatencyCell.vue',
  LegalDocument: 'components/app/LegalDocument.vue',
  LegalSettingsCard: 'components/console/LegalSettingsCard.vue',
  LoadingOverlay: 'components/app/LoadingOverlay.vue',
  MetricTwoLine: 'components/app/MetricTwoLine.vue',
  MobileCard: 'components/app/MobileCard.vue',
  MobileCardField: 'components/app/MobileCardField.vue',
  MobileCardList: 'components/app/MobileCardList.vue',
  MarketingConditionEditor: 'components/app/MarketingConditionEditor.vue',
  MarketingConditionSummary: 'components/app/MarketingConditionSummary.vue',
  ModelCallsCard: 'components/app/ModelCallsCard.vue',
  ModelIcon: 'components/app/ModelIcon.vue',
  MultiSelectCombobox: 'components/app/MultiSelectCombobox.vue',
  NumberInput: 'components/app/NumberInput.vue',
  PageHeader: 'components/app/PageHeader.vue',
  PagerBar: 'components/app/PagerBar.vue',
  PaymentOrdersCard: 'components/app/PaymentOrdersCard.vue',
  PasswordInput: 'components/app/PasswordInput.vue',
  PieChart: 'components/app/PieChart.vue',
  MailDomainPie: 'components/app/MailDomainPie.vue',
  PriceCell: 'components/app/PriceCell.vue',
  PricingModeBadge: 'components/app/PricingModeBadge.vue',
  ProviderConfigForm: 'components/app/ProviderConfigForm.vue',
  ProviderCredentialsPanel: 'components/app/ProviderCredentialsPanel.vue',
  QrCode: 'components/app/QrCode.vue',
  QuotaCardsTable: 'components/app/QuotaCardsTable.vue',
  RangeToggle: 'components/app/RangeToggle.vue',
  RankingBoard: 'components/app/RankingBoard.vue',
  RowActions: 'components/app/RowActions.vue',
  SearchInput: 'components/app/SearchInput.vue',
  SecretTextarea: 'components/app/SecretTextarea.vue',
  SettingsSwitchRow: 'components/app/SettingsSwitchRow.vue',
  StackTable: 'components/app/StackTable.vue',
  TablePanelSkeleton: 'components/app/TablePanelSkeleton.vue',
  StatusSwitchCell: 'components/app/StatusSwitchCell.vue',
  VisibilityCell: 'components/app/VisibilityCell.vue',
  UsageDailyTable: 'components/app/UsageDailyTable.vue',
  StatCards: 'components/app/StatCards.vue',
  TokenUsageCell: 'components/app/TokenUsageCell.vue',
  TrendChart: 'components/app/TrendChart.vue',
  TrendMetricMenu: 'components/app/TrendMetricMenu.vue',
  TrendSeriesLegend: 'components/app/TrendSeriesLegend.vue',
  ModelTrendLegend: 'components/app/ModelTrendLegend.vue',
  TruncatedText: 'components/app/TruncatedText.vue',
  UptimeBars: 'components/app/UptimeBars.vue',
  UsageTrendCard: 'components/app/UsageTrendCard.vue',
  UpstreamModelsPanel: 'components/app/UpstreamModelsPanel.vue',
  UpstreamOAuthFlowPanel: 'components/app/UpstreamOAuthFlowPanel.vue',
  DriverWebsiteLink: 'components/app/DriverWebsiteLink.vue',
  UsageTrendPanel: 'components/app/UsageTrendPanel.vue',
  UserKeyCell: 'components/app/UserKeyCell.vue',
  WalletTransactionsTable: 'components/app/WalletTransactionsTable.vue',
  // IODINE_V1 D8（令⑦）：console / account 业务件（页面只经本目录 import）
  DataMaintenanceCard: 'components/console/DataMaintenanceCard.vue',
  ErrorRegistryCard: 'components/console/ErrorRegistryCard.vue',
  FooterSettingsCard: 'components/console/FooterSettingsCard.vue',
  IngressLinesCard: 'components/console/IngressLinesCard.vue',
  InviteRelationsPanel: 'components/console/InviteRelationsPanel.vue',
  MailOutboxCard: 'components/console/MailOutboxCard.vue',
  MailPolicyCard: 'components/console/MailPolicyCard.vue',
  MailSendersCard: 'components/console/MailSendersCard.vue',
  MailDomainDistributionCard: 'components/console/MailDomainDistributionCard.vue',
  UsersAnalyticsSkeleton: 'components/console/UsersAnalyticsSkeleton.vue',
  UsersAnalyticsPanel: 'components/console/UsersAnalyticsPanel.vue',
  ModelMetadataSyncCard: 'components/console/ModelMetadataSyncCard.vue',
  ModelSyncCard: 'components/console/ModelSyncCard.vue',
  BillingHoldCard: 'components/console/BillingHoldCard.vue',
  CommunityGroupsCard: 'components/console/CommunityGroupsCard.vue',
  PaymentSettingsCard: 'components/console/PaymentSettingsCard.vue',
  PlatformModelsPanel: 'components/console/PlatformModelsPanel.vue',
  TagLibraryDialog: 'components/console/TagLibraryDialog.vue',
  WalletLedgerPanel: 'components/console/WalletLedgerPanel.vue',
  ProfileEditHost: 'components/account/ProfileEditHost.vue',
  ProtocolsCard: 'components/console/ProtocolsCard.vue',
  ReservedUsernamesCard: 'components/console/ReservedUsernamesCard.vue',
  SettingsGroup: 'components/console/SettingsGroup.vue',
  UsersPanel: 'components/console/UsersPanel.vue',
  OAuthButtonGroup: 'components/oauth/OAuthButtonGroup.vue',
  OAuthIdentitiesCard: 'components/oauth/OAuthIdentitiesCard.vue',
  OAuthProviderIcon: 'components/oauth/OAuthProviderIcon.vue',
  OAuthProvidersCard: 'components/oauth/OAuthProvidersCard.vue',
} as const