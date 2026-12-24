//! 鉴权读路径不再缓存：每请求直接查用户、会话与 API Key。
//!
//! 撤销/停用/轮换在数据库事务提交后立即对下一请求生效；没有 TTL、纪元
//! 失效或进程内 map。

use std::sync::Arc;

use hermes_router_identity_types::session_store::SessionRow;
use hermes_router_identity_types::store::{self, UserRow};
use sqlx::SqlitePool;

use crate::credentials::ActiveCredential;

#[derive(Clone, Default)]
pub struct AuthCache;

impl AuthCache {
    pub async fn user(
        &self,
        pool: &SqlitePool,
        user_id: &str,
    ) -> sqlx::Result<Option<Arc<UserRow>>> {
        Ok(store::find_by_id(pool, user_id).await?.map(Arc::new))
    }

    pub async fn active_key(
        &self,
        pool: &SqlitePool,
        lookup: &dyn crate::credentials::CredentialLookup,
        key_hash: &str,
    ) -> sqlx::Result<Option<ActiveCredential>> {
        lookup.find_active_by_hash(pool, key_hash).await
    }

    pub async fn session(
        &self,
        pool: &SqlitePool,
        sid: &str,
    ) -> sqlx::Result<Option<Arc<SessionRow>>> {
        Ok(hermes_router_identity_types::session_store::find(pool, sid)
            .await?
            .map(Arc::new))
    }

    pub fn hit_count(&self) -> u64 {
        0
    }

    pub fn miss_count(&self) -> u64 {
        0
    }

    pub fn users_len(&self) -> usize {
        0
    }

    pub fn keys_len(&self) -> usize {
        0
    }

    pub fn sessions_len(&self) -> usize {
        0
    }
}
