//! 数据库仓储层(BP §3.2 `db/`):连接池、模型定义、迁移。
//! 时间戳统一 RFC3339 字符串(TEXT),与迁移默认值同格式。

// ─── PLATINUM_V1 D16:db 命名空间分域登记(PL-20 跨域 import 禁令锚)────────
// 域分组 = 本文件登记(物理子目录化随 platform binary 触发线,§8.5 二期);
// **跨域 import 禁令**:经济域仓储文件(commerce crate)禁 import 业务仓储
// 符号,业务仓储文件禁 import 经济域符号(C17/C18 JOIN 断言的 import 级扩展);
// 中性助手(now_epoch/b2i/like_escape 等)两域共用合法。

// 〔业务域〕token 路由:厂商/渠道/端点/凭据/模型/路由/在途流
// (用量账 call_logs + 查询门面 usage_spec 住 hermes-router-usage-sqlite;
//  消费面直接 import hermes_router_usage_sqlite)
pub mod channel_credentials;
pub mod channel_endpoints;
pub mod channels;
// RADON_V1 D3/D7:平台实例聚合根 + 用户凭证零密文侧表
pub mod guardrail;
pub mod guardrail_log;
pub mod provider_credential_health;
pub mod provider_credentials;
pub mod provider_instances;
// 平台模型关联路由健康(上游模型对平台模型负责)
pub mod virtual_model_route_health;
// RADON_V1 D7:上游授权在途流(表 042/068 保留;引擎路由随实例模型恢复)
pub mod ingress_lines; // CHROMA_V1 D4:对外线路实体化(逐线启停;旧 system_settings 单键退役)
pub mod physical_models;
pub mod upstream_flows;
// AURUM_V2 D3：平台账户财务面仓储（账本投影 + 结算批次）
pub mod route_targets;
pub mod routing_policies;
// DATA_RETENTION_V1:可配置 TTL 释放(营销/安全审计等短生命周期数据)
pub mod retention;
// COLD_ARCHIVE_V1:按量把最旧调用记录导出到冷 SQLite 文件
pub mod archive;
// HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):上游账号禁用窗事实源
// (进程内集合退为缓存;跨重启 + 管理端可见可解除 + 到期语义)
pub mod account_blocks;
pub mod video_tasks;
pub mod virtual_models;
// PLATINUM_V2 D2:Catalog 域持久化(模型事实/覆盖/源/运行史/别名)
pub mod catalog;
// 〔业务域〕凭据(api_keys = 业务域凭据,裁定 J-4/P-6;鉴权读面 = 端口实现)
pub mod announcements;
pub mod api_keys;
// 〔业务域〕横切编排(密文域注册表 D14;域闭包含平台域委托 = 合法方向)
pub mod secrets;
// 〔平台域机制,域注册〕settings 键属主面(D8:平台键 = account,业务键 = 本域
// db::settings;数值域两登记表合并读)
pub mod settings;
// WO-162(令①):奖励任务证据取数(宿主组合面;奖励域零跨域 JOIN)
pub mod reward_evidence;

// 〔平台域数据治理〕客户端身份白名单(OPAL_V1 D11,宿主 065;分类引擎 = 统计核心)
pub mod client_whitelist;
// 〔平台域数据治理〕模型厂商识别规则(YTTERBIUM_V1 D3 令③;归类引擎 = 统计核心)
pub mod model_vendor_rules;
// 〔业务域〕公共模型标签库(平台模型多选引用;候选集唯一来源)
pub mod model_tags;
// 〔平台域数据治理〕邮箱域名识别规则(UNQUADUNIUM_V1 令④;规则匹配,清单 = 数据)
pub mod email_domain_rules;

// 〔平台域实现,经兼容别名〕领域代码住 foundation crate(PLATINUM D4):
// 身份域 = account;经济域 = commerce。调用点零改动的过渡别名(D16 分域后
// 渐进收敛,拆独立 platform binary 时随呈现面一同迁出)。
pub use hermes_router_account::senders as mail_senders; // ATLAS_V1 D9:领域实现迁至 account::senders(兼容别名,调用点渐进收敛)
pub use hermes_router_account::templates as mail_templates; // ORBIT_V1 D1:邮件模板集领域实现归 account(同上范式)
pub use hermes_router_commerce::{idempotency, redeem_escrow, topup, wallet};
pub mod users;

// HYDRARGYUM_V1 D9(第七十次业主令①):升级运维探针 `count_users_without_subscription`

/// COBALT_V1 D14(V355):用户是否测试人员(`users.is_tester`)。
///
/// 测试档平台模型(`model_tier = 'test'`)仅测试人员可调用/可见。查数失败
/// **fail-closed**(返回 false ⇒ 非测试人员)—— 门禁面绝不因内部故障放行。
pub async fn user_is_tester<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    exe: E,
    user_id: &str,
) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT is_tester FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(exe)
        .await
        .ok()
        .flatten()
        .map(|v| v != 0)
        .unwrap_or(false)
}

/// 保留用户名仓储(PORTAL_V3 D6):领域实现在 account crate(身份域),
/// 此处 re-export 供管理端处理器统一经 db 命名空间访问。
pub use hermes_router_account::reserved as reserved_names;

/// 金额单位单源(AURUM_V1 D1):金额持久化 = 整数 micro-USD,线上 USD 十进制。
pub use hermes_core_primitives::money;

/// epoch 时间/状态新类型(APOGEE_V1 V2:全库时间存储 epoch 秒 INTEGER;
/// 序列化边界 TimeStamp 派生 RFC3339,API 契约不变)。
pub use hermes_core_data::{Outcome, PageWindow, TimeStamp};

// WO-151(业主令⑤ 解耦首批):通用 db 助手**单一住址** = `hermes-router-platform`
// 的 `db` 模块(基础设施层)。本 crate 原 5 枚同形实现(now_epoch/input_epoch/
// is_unique_violation/b2i/like_escape)退役为 re-export —— 消「双份同形、手工
// 同步」的第二事实源(注释自认「与网关 db::… 同形」即耦合自证)。调用点路径
// `db::xxx` 不变,零行为变化。
pub use hermes_router_platform::db::{
    b2i, input_epoch, is_unique_violation, like_escape, now_epoch,
};

// ─── 模态声明(CALIBER_V1 D4)已随 VERTEX_V1 D1 整体退役 ──────────────────────
// 网关不感知模型能力(V9 不变量):input/output 模态与上下文长度列已从 schema
// 物理删除(031),本模块不再提供任何模态编解码原语(审计 VX1 禁词域)。
