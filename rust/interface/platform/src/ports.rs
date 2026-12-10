//! 跨域端口(GADOLINIUM_V1 D4;DIP —— 端口住消费方即本 crate,实现住
//! 组合根 hermes-router-gateway):平台呈现对**业务/统计核心设施**的接缝族。
//! 平台侧零业务符号;组合根在 `AppState::new` 注入实现(state 端口持位)。
//!
//! FERRUM_V1 FR-29:`ModelDirectoryPort` 随订阅计划进度面(`/v1/plans`)退役 ——
//! 端口、state 持位与组合根实现同批删除(零读取者 = 死接缝)。

use async_trait::async_trait;
use sqlx::SqlitePool;

/// API 密钥计数端口(业主裁决 1:API Keys = AI 业务域内聚;用户治理出参
/// `get_user` 既有契约的 key_count 组成件)。实现 = 网关 db::api_keys。
#[async_trait]
pub trait ApiKeyCountPort: Send + Sync {
    async fn count_for_user(&self, pool: &SqlitePool, user_id: &str) -> sqlx::Result<i64>;
}

/// **识别域注册表重载端口**(两枚注册表同住统计核心,平台零 usage 依赖 ⇒
/// 经本端口注入;实现住组合根):
/// * 客户端身份白名单(`hermes-router-usage::client_registry`)—— 白名单 CRUD 后热重建;
/// * 模型厂商规则(YTTERBIUM_V1 D3 令③,`hermes-router-usage::vendor_registry`)——
///   规则 CRUD 后热重建(与客户端侧同范式:写后即生效,不待重启/不待再归因)。
#[async_trait]
pub trait ClientRegistryPort: Send + Sync {
    async fn reload_client_registry(&self, pool: &SqlitePool) -> sqlx::Result<usize>;

    /// 模型厂商规则快照热重建(返回 active 行数;零 active 行 = 回落编译期常量)。
    async fn reload_vendor_registry(&self, pool: &SqlitePool) -> sqlx::Result<usize>;
}

/// 访问域派生端口:回调腿 redirect_uri base(身份 OAuth/上游凭据 OAuth/支付
/// 回调三消费;「本次访问域是什么」单源实现住 iam::resolve_oauth_base)。
/// 实现住组合根(包装该单源;平台零 iam 依赖)。
pub trait OAuthBasePort: Send + Sync {
    fn resolve_oauth_base(
        &self,
        public_base_url: Option<&str>,
        headers: &axum::http::HeaderMap,
        peer_trusted: bool,
    ) -> Option<(String, bool)>;
}

/// 协议目录端口:协议启停快照(settings GET/PUT)需「平台可见协议闭集 +
/// 展示名 + ingress 前缀」;注册表本体住网关 `api::protocols::PROTOCOL_REGISTRY`
/// (drivers Protocol 枚举源)。实现 = 网关(单源直下,零第二份)。
pub trait ProtocolCatalogPort: Send + Sync {
    /// 协议快照闭集([(设置键 wire 名, 展示名, ingress 前缀)];序 = 注册表序)。
    fn protocol_specs(&self) -> Vec<(String, String, String)>;
}

/// 用户维预聚合墓碑端口(UNPENTENNIUM D6,业主令⑤):删户**同事务**回填
/// rollup 用户维墓碑(`unbind_rollup_user_tx`)—— 归因 SQL 住统计核心,
/// platform 禁 usage 反向边(ND-04/GD-01 负控)⇒ 端口住消费方,实现住组合根
/// (网关 usage-sqlite 装配;与既有五端口同 DIP 形态)。
/// 调用方持已开启事务(CU-12 崩溃窗纪律:提交后另起事务 = detail 已并哨兵
/// 而 rollup 仍带原键,3600s 巡检才显形)。
#[async_trait]
pub trait RollupTombstonePort: Send + Sync {
    async fn unbind_user_tx(
        &self,
        conn: &mut sqlx::SqliteConnection,
        user_id: &str,
    ) -> sqlx::Result<()>;
}
