//! 平台域 settings 键属主面 + 兼容别名(GADOLINIUM_V1 D4;领域实现单源
//! = foundation 套件,本命名空间维持调用点形态 —— 网关 db/mod.rs 同范式)。

pub mod client_whitelist;
// T4:方言原语(占位符/时钟/UPSERT 纯函数;PostgreSQL Phase 2 接入点)
pub mod dialect;
/// 数据库句柄抽象别名:未来 PostgreSQL 适配只改此处;端口 trait 与上层
/// 签名不出现 SQLite 类型名(边界门禁 `scripts/validation/sqlite_boundary.mjs`)。
pub type DbPool = sqlx::SqlitePool;
pub type DbConnection = sqlx::SqliteConnection;
// HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-009/V-010/V-015):错误契约登记簿
// (码 → 状态 / 允许责任域集合 / 文案模板 / 上游透传位 / 保护性拒绝)
pub mod error_registry;
// 热路径错误归因规则(行类型 + 活跃查询;入 GatewaySnapshot,推理请求零回源)
pub mod error_rules;
// YTTERBIUM_V1 D3(业主令③):模型厂商识别规则注册表层(对标 client_whitelist)
pub mod model_vendor_rules;
// UNQUADUNIUM_V1 令④:邮箱域名识别规则注册表层(与厂商/客户端识别同构:只做规则匹配)
pub mod email_domain_rules;
// IRIDIUM_V1 D6（令⑫⑬）：平台账户单例仓储
// AURUM_V2 D1：平台上游单例已物理退役（平台账户 = 纯财务对手方）。
pub mod secrets;
pub mod settings;
pub mod users;
// 业主令⑧:兑换码管理读模型(铸币日累计) —— handler 零 SQL。
// 发件池批量写模型(集合查询/启停/删除) —— handler 零 SQL。
pub mod mail_senders_batch;
// MAGNESIUM_V1 D5(业主令⑤):管理端用户分析聚合(增长/活跃/邮箱/第三方;零 schema 变更)
pub mod user_analytics;
// LAWRENCIUM_V1 D8(第一百次业主令⑪):铸币待批单(双人复核 + 日累计上限;
// 表属主 = commerce 2079,平台面唯一读写下沉 —— SQL 禁住 api handler)。
pub mod mint;

pub use hermes_router_account::reserved as reserved_names;
// 领域实现单源兼容别名(与网关 db/mod.rs 同范式;PLATINUM D4/D16):
pub use hermes_core_data::{Outcome, PageWindow, TimeStamp};
pub use hermes_core_primitives::money;
pub use hermes_router_account::senders as mail_senders;
pub use hermes_router_account::templates as mail_templates;
pub use hermes_router_commerce::{idempotency, topup, wallet, withdrawal};

// UNHEXQUADIUM_V1 TH-WP-02:数据助手析出 hermes-router-platform-core(业务中立);
// 调用点路径形态零改动(WO-151 B6 单源化同法)。
pub use hermes_router_platform_core::db::{
    b2i, input_epoch, is_unique_violation, like_escape, now_epoch,
};
