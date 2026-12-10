//! 网关凭据查找端口(PLATINUM_V1 D2 腿 a;J-4 合法接缝):
//! 鉴权关节自身**零业务表 SQL** —— `api_keys` 属业务域凭据(P-6),查表
//! 验真/停用判定/节流心跳由网关实现本端口后经 [`crate::state::HttpAuth`]
//! 构造期注入。iam 与纯 JWT 场景注入 [`NoCredentials`] 桩(fail-closed:
//! 密钥路径恒 401 `invalid_api_key`)。
//!
//! 哈希派生单源 [`api_key_hash`] = `shared::crypto::sha256_hex`(创建与
//! 验真同一派生;STACK_V1 S1.1)。

use hermes_core_data::TimeStamp;
use sqlx::SqlitePool;

/// last_used_at 节流窗口(秒):减少 SQLite 单写者写放大
pub const LAST_USED_THROTTLE_SECS: i64 = 60;

/// SHA-256 → 小写十六进制(密钥哈希派生单源;`shared::crypto` 唯一实现,
/// 本符号为其语义 re-export;网关 `crypto::sha256_hex` 同源转发)。
pub use hermes_core_primitives::crypto::sha256_hex;

/// 完整密钥明文 → 库中哈希(创建/验真同一派生,唯一单源)。
pub fn api_key_hash(full_key: &str) -> String {
    sha256_hex(full_key.as_bytes())
}

/// 端口返回的最小活跃凭据投影:鉴权管线只需要归属与归因两个事实,
/// 不携带业务行全字段(行类型属网关 `db::api_keys`)。
#[derive(Debug, Clone)]
pub struct ActiveCredential {
    pub id: i64,
    pub user_id: String,
}

/// 网关凭据查找端口(J-4)。实现方 = 业务域(网关 `db::api_keys`);
/// `disabled_message` 渲染业务属主文案(`error_api_key_disabled` 键,
/// D8 属主注册制后经网关 settings 门面),稳定 code 由关节语义面持有。
#[async_trait::async_trait]
pub trait CredentialLookup: Send + Sync + 'static {
    /// 按哈希查活跃密钥(is_active = 1;查表命中即验真,与前缀解耦)。
    async fn find_active_by_hash(
        &self,
        pool: &SqlitePool,
        key_hash: &str,
    ) -> sqlx::Result<Option<ActiveCredential>>;

    /// 停用判定:hash 存在但 is_active = 0 → 401 `api_key_disabled`;
    /// 不存在 → 通用 401。零泄露:实现方不得回任何行数据。
    async fn exists_by_hash_disabled(
        &self,
        pool: &SqlitePool,
        key_hash: &str,
    ) -> sqlx::Result<bool>;

    /// 节流更新 last_used_at(失败不影响调用;实现方自行吞错或返回)。
    async fn touch_last_used(&self, pool: &SqlitePool, id: i64, now: TimeStamp)
        -> sqlx::Result<()>;

    /// 停用文案(业务属主渲染;code/type 由 [`crate::core::AuthFailure`] 语义面持有)。
    async fn disabled_message(&self, pool: &SqlitePool) -> String;
}

/// 空实现(iam / 纯 JWT 消费方 / 测试夹具):密钥路径恒「查无此钥」,
/// 结构上不可能放行任何密钥凭证。
pub struct NoCredentials;

#[async_trait::async_trait]
impl CredentialLookup for NoCredentials {
    async fn find_active_by_hash(
        &self,
        _pool: &SqlitePool,
        _key_hash: &str,
    ) -> sqlx::Result<Option<ActiveCredential>> {
        Ok(None)
    }

    async fn exists_by_hash_disabled(
        &self,
        _pool: &SqlitePool,
        _key_hash: &str,
    ) -> sqlx::Result<bool> {
        Ok(false)
    }

    async fn touch_last_used(
        &self,
        _pool: &SqlitePool,
        _id: i64,
        _now: TimeStamp,
    ) -> sqlx::Result<()> {
        Ok(())
    }

    async fn disabled_message(&self, _pool: &SqlitePool) -> String {
        String::new()
    }
}
