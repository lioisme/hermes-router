//! hermes-router-iam — 身份呈现层(RECTIFY_V3 D7;PORTAL_V3 D4/D5 扩展;
//! TERRA_V1 D7 模块化:本文件只留 crate 根装配与模块声明)。
//!
//! 职责边界:
//! * **只做 HTTP 呈现**:参数校验 → account 领域调用 → 稳定 code 错误映射;
//! * 订阅/套餐等**业务**语义留在网关 crate(/auth/me 的订阅段由网关组装);
//! * 经 `IamState` 携带领域依赖(`JwtService`/`Mailer`/开关读取),由
//!   装配层注入;`IamState: FromRef<S>` 泛型约束使其可合并进任意含它的状态。
//!
//! PORTAL_V3 端点矩阵(链接式 `GET /auth/verify?token=` 零兼容退役)↔ 流程分文件
//! 的对应关系(TERRA_V1 D7,**逐字节平移、零行为变化**):
//! * `register` —— `POST /auth/register`(发码 = 事务性 outbox 入队,TUNGSTEN D17);
//! * `login` —— `POST /auth/login` + `POST /auth/refresh`(jti 单次 + `ver` 快照);
//! * `verification` —— 验证码三流程:`email/verify` / `resend-verification` /
//!   换绑两步(`email/change` + `/confirm`)/ 忘记密码两步(`password/reset` + `/confirm`);
//! * `profile` —— 自助资料(`PUT /auth/username` / `PUT /auth/password`,全部密码确认);
//! * `oauth` —— 授权码登录与身份绑定面(RFC 6749 §4.1,AURUM_V1 D8);
//! * `state` —— `IamState`/`IamError` 与五条流程共用的取数、门禁、限流辅助;
//! * `router` —— `/auth/*` 路由表的唯一装配点。
//!
//! 业务发信一律经 outbox(worker 退避重投,失败不丢邮件);邮件语种按
//! Accept-Language 单源判定(`account::mailer::Locale::resolve`,V77)。

/// 客户端真实 IP 提取器(GRANITE_V1 D9;解析核单源 shared::net)。
pub mod client_ip;

mod email_otp;
mod login;
mod oauth;
mod profile;
mod register;
mod router;
mod session;
mod state;
mod verification;

// 跨 crate 可见面(装配层与网关只吃这三枚;其余一律 crate 内)。
pub use oauth::resolve_oauth_base;
pub use router::routes;
pub use state::{IamError, IamState};
