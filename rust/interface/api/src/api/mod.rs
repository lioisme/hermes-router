//! 对外 API 路由组装(BP §3.2 `api/`)。

pub mod admin;
// 令②(第一百一十九次):公告通知(一套事实 + 多呈现位)
pub mod analytics;
pub mod announcements;
// UNQUADUNIUM_V1 令⑮:协议面余额查询(OpenAI/Gemini/Anthropic 命名空间)
pub mod balance;
pub mod catalog;
pub(crate) mod events;
pub mod fence_response;
pub mod gateway;
pub mod ingress_lines;
pub mod keys;
// WO-164 令⑦:隐私政策/服务条款(公开只读启用页 + 管理读写)
pub mod legal;
pub mod params;
pub mod platform;
// RADON_V1 D3/D5/D7/D8：平台实例管理面 + 用户实例目录/凭证/指标
pub mod guardrail;
pub mod protocols;
pub mod provider_credentials;
pub mod provider_instances;
pub mod reports;
pub mod security_fence;
pub mod upstream_oauth;
// WO-162(令①③):奖励中心(任务/领取/额度卡;经济代付走 commerce 折让维度)
pub mod promotion;
