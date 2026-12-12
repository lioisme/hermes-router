//! 鉴权关节状态(APOGEE_V1 D4):pool + JWT + 受信代理链 + metrics 凭证。
//!
//! 受信代理 CIDR 为 `RwLock<Arc<Vec<Cidr>>>` 快照(D-3:settings 键化后
//! 管理台写入热重建,请求期零解析换页);启动期以 env/配置播种。

use std::net::IpAddr;
use std::sync::Arc;

use hermes_core_primitives::net::Cidr;
use hermes_router_identity_types::jwt::JwtService;
use hermes_router_identity_types::store::UserRow;
use parking_lot::RwLock;
use sqlx::SqlitePool;

use crate::credentials::{ActiveCredential, CredentialLookup};

/// 统一鉴权关节状态(网关 `AppState` 与 iam `IamState` 各投影一份,同源)。
/// `credentials` = 凭据查找端口(PLATINUM_V1 D2/J-4):网关注入业务实现,
/// iam 与纯 JWT 消费方注入 [`crate::credentials::NoCredentials`] 桩。
#[derive(Clone)]
pub struct HttpAuth {
    pub pool: SqlitePool,
    pub jwt: JwtService,
    /// 受信代理 CIDR 快照(热重建持位)
    pub trusted: Arc<RwLock<Arc<Vec<Cidr>>>>,
    /// `/metrics` 令牌(空 = 仅环回;恒定时间比较见 [`crate::metrics`])
    pub metrics_token: Arc<String>,
    /// 凭据查找端口(密钥路径唯一通道;关节自身零业务表 SQL)
    credentials: Arc<dyn CredentialLookup>,
    /// CURIUM D6(CU-14):鉴权缓存(用户行 + 密钥哈希;纪元整代失效 + 30s TTL)
    pub cache: crate::cache::AuthCache,
}

impl HttpAuth {
    pub fn new(
        pool: SqlitePool,
        jwt: JwtService,
        trusted: Vec<Cidr>,
        metrics_token: String,
        credentials: Arc<dyn CredentialLookup>,
    ) -> Self {
        Self {
            pool,
            jwt,
            trusted: Arc::new(RwLock::new(Arc::new(trusted))),
            metrics_token: Arc::new(metrics_token),
            credentials,
            cache: crate::cache::AuthCache::default(),
        }
    }

    /// CURIUM D6(CU-14):用户行缓存读(JWT 路径 + 密钥路径共 用;零逐请求回源)。
    pub async fn cached_user(
        &self,
        user_id: &str,
    ) -> sqlx::Result<Option<std::sync::Arc<UserRow>>> {
        self.cache.user(&self.pool, user_id).await
    }

    /// Per-session row cache (2026-12-13): JWT auth checks revocation/expiry.
    pub async fn cached_session(
        &self,
        sid: &str,
    ) -> sqlx::Result<Option<Arc<hermes_router_identity_types::SessionRow>>> {
        self.cache.session(&self.pool, sid).await
    }

    /// CURIUM D6(CU-14):活跃密钥缓存读(哈希负缓存含;超限清空有界)。
    pub async fn cached_active_key(
        &self,
        key_hash: &str,
    ) -> sqlx::Result<Option<ActiveCredential>> {
        self.cache
            .active_key(&self.pool, self.credentials.as_ref(), key_hash)
            .await
    }

    /// 运行期取证计数器(零点查判据;集成测试断言面)。
    pub fn auth_cache_hits(&self) -> u64 {
        self.cache.hit_count()
    }

    pub fn auth_cache_misses(&self) -> u64 {
        self.cache.miss_count()
    }

    /// 凭据查找端口访问点(resolve 密钥路径唯一入口)。
    pub fn credential_lookup(&self) -> &Arc<dyn CredentialLookup> {
        &self.credentials
    }

    /// 请求期快照换页(零解析)。
    pub fn trusted_snapshot(&self) -> Arc<Vec<Cidr>> {
        self.trusted.read().clone()
    }

    /// D-3 热重建:管理台写 `trusted_proxy_cidrs` 后整体替换(非法 CIDR 由
    /// 写入口校验拒绝,此处只做原子换页)。
    pub fn rebuild_trusted(&self, cidrs: Vec<Cidr>) {
        *self.trusted.write() = Arc::new(cidrs);
    }

    /// 对端是否受信代理(OAuth 回调 Host 派生等场景的信任闸)。
    /// MEITNERIUM_V1 D2(M11):对端先做 IPv4-mapped IPv6 规范化再判定
    /// (双栈监听下 `::ffff:` 形态跨族恒 false 的失配根因)。
    pub fn is_trusted_peer(&self, remote: IpAddr) -> bool {
        let remote = hermes_core_primitives::net::canonical_ip(remote);
        self.trusted_snapshot()
            .iter()
            .any(|cidr| cidr.matches(remote))
    }
}
