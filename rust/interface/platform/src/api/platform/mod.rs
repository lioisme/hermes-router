//! 通用平台管理域(platform,APEX_V1 D6 要求⑥)。
//!
//! 所有权台账(TERRA_V1 D2 收口;PLATINUM_V1 D7 / APEX_V1 D6 范式,
//! 审计 AX1/TE-02 族机读):
//! * **通用域端点全落本目录**(二期已完成,`admin_settings.rs` 物理删除):
//!   `users.rs` 用户治理与防护矩阵 / `settings.rs` 系统设置(V8 可控变量面)/
//!   `mail.rs` 发件池·邮件素材·场景绑定·内置主题 / `reserved.rs` 保留名群组与名单 /
//!   `ops.rs` 备份·恢复·主密钥轮换·管理审计(C15 内联 SQL 唯一豁免面随之改指此)/
//!   `economy.rs` + `economy_admin.rs` 经济域(领域实现 = `hermes-router-commerce`)/
//!   `oauth.rs` 第三方平台治理 / `invites.rs` 邀请域(领域实现 = `hermes-router-invite`);
//! * 历史 `/admin/plans/{id}` 桥面已随订阅域物理退役（FERRUM_V1 D5），本目录
//!   不再保留任何计划/订阅路由；业务面（渠道/模型/路由/用量）的域声明见
//!   `admin.rs` 文件头；
//! * **在册耦合(二期抽独立项目前须端口化)**:`users.rs` 的本人 API 密钥计数
//!   (取数点单源锚 = `TE-02l`;`get_user` 出参契约既有不可破)—— 记为候选接缝
//!   J-8(ARCHITECTURE §8.5);除该点与 `ops.rs` 的表名清单/自检 fixture 外,
//!   本目录零业务仓储引用(TE-02l/m/n/o 机检);
//! * 平台域文件(**本目录**)禁引用**业务域**仓储与表符号(供应商/渠道、
//!   上下游模型、分流规则、调用日志、API 密钥等;`plans/subscriptions` 已随
//!   PLATINUM P-2 改判平台域,不再是业务禁词);
//! * 唯一合法共享 = `AppState`(池/OAuth 注册表/设置通道)+ 身份域
//!   (`hermes-router-account::*`)+ 用户域通用仓储;
//! * 依赖方向恒为 业务 → 通用,禁反向 —— 二期抽独立项目时本目录 = 刀口。

pub mod client_whitelist;
pub mod economy;
pub mod economy_admin;
// WO-153 令③/④:兑换码域独立成件(收款 ⇄ 兑换码分治;TERMS §36)
pub mod redeem_admin;
// UNQUADUNIUM_V1 令④:邮箱域名识别规则(与客户端/厂商识别同构的规则面)
pub mod email_domain_rules;
pub mod model_vendor_rules;
// RUTHENIUM_V1 D11:邀请域(关系事务;奖励属消费方域,V95)
pub mod invites;
// TERRA_V1 D2/VM-03:邮件域与保留名(自 admin_settings.rs 摘出)
pub mod mail;
// TERRA_V1 D2/VM-03:运维面(备份/恢复/主密钥轮换/管理审计)归口
pub mod oauth;
pub mod ops;
pub mod payments;
pub mod payments_admin;
// IRIDIUM_V1 D6 的平台上游单例已随 AURUM_V2 D1 物理退役：
// 平台账户 = 纯财务对手方，不再持有任何上游连接。
pub mod reserved;
// TERRA_V1 D2/VM-02:通用域呈现二期摘出(用户治理 / 系统设置)
pub mod settings;
pub mod users;

use axum::Router;

use crate::PlatformState;

/// 通用管理域路由聚合(lib.rs 单次 merge;新增通用域 = 本函数增行)。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        .merge(client_whitelist::routes())
        .merge(model_vendor_rules::routes())
        .merge(email_domain_rules::routes())
        .merge(economy::routes())
        .merge(economy_admin::routes())
        .merge(redeem_admin::routes())
        .merge(invites::routes())
        .merge(oauth::routes())
        .merge(mail::routes())
        // BISMUTH_V1:支付域(用户面 + 管理面;回调腿走 public_routes 顶层装配)
        .merge(payments::routes())
        .merge(payments_admin::routes())
        .merge(ops::routes())
        .merge(reserved::routes())
        .merge(users::routes())
        .merge(settings::routes())
}
