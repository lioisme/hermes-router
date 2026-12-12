//! 鉴权关节缓存(CURIUM_V1 D6 / 第九十三次业主令⑤ / CU-14)。
//!
//! 病灶:JWT 每请求点查用户行、sk- 每请求点查密钥行 + 用户行 —— 撤销即时性
//! 用 100% 流量的固定 DB 税购买,随 QPS 线性放大(单写者 SQLite 池竞争)。
//!
//! 语义保持设计(双保险):
//! * **纪元整代失效(主闸,即时)**:鉴权相关变更原语(账户域 `store` 三处 +
//!   密钥域轮换/启停/删除)推高 `hermes_core_primitives::auth_epoch`,条目带纪元,
//!   纪元不符 = miss(进程内零滞后,变更原语闭集内建 bump,零钩子遗漏面);
//! * **TTL 30s(兜底)**:跨实例/人改库场景的收敛上界(Q-6 A)。
//!
//! 有界性:用户条目 ≤ 用户数;密钥条目(含负缓存)超 [`MAX_KEY_ENTRIES`]
//! 即清空(探测泛洪下内存有界;TTL 亦兜底)。命中/未命中计数器 =
//! 零点查判据的可观测面。`Clone` 共享同一内核(HttpAuth 克隆不分裂缓存)。
//! 锁纪律:两把锁作用域内零 await(抓取在锁外、写入纯同步)。
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hermes_core_primitives::auth_epoch;
use hermes_router_identity_types::session_store::SessionRow;
use hermes_router_identity_types::store::{self, UserRow};
use parking_lot::Mutex as ParkingMutex;
use sqlx::SqlitePool;

use crate::credentials::ActiveCredential;

/// 缓存 TTL(Q-6 A):30s。撤销/停用/轮换的**进程内**即时性由纪元闸承载,
/// TTL 只兜底跨实例与人改库。
const TTL: Duration = Duration::from_secs(30);

/// 条目上限(用户/密钥两图共用;密钥图含负缓存,随机探测下超限即清空 = 有界内存)。
const MAX_ENTRIES: usize = 50_000;

/// 软上限(UNTRIBIUM_V1 F3):超过即先逐出过期/换纪元条目再做插入 ——
/// 旧行为在到顶前对 TTL 过期条目零回收,密钥图(无界键空间)只会单调涨到
/// 硬上限;软上限让稳态驻留 ≈ 真实工作集(30s TTL 内活跃键),而非逼近 5 万。
const SOFT_CAP: usize = 4_096;

type SessionEntry = Entry<Option<Arc<SessionRow>>>;

struct Entry<T> {
    value: T,
    at: Instant,
    epoch: u64,
}

struct Inner {
    users: ParkingMutex<HashMap<String, Entry<Option<Arc<UserRow>>>>>,
    keys: ParkingMutex<HashMap<String, Entry<Option<ActiveCredential>>>>,
    sessions: ParkingMutex<HashMap<String, SessionEntry>>,
    hits: AtomicU64,
    misses: AtomicU64,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            users: ParkingMutex::new(HashMap::new()),
            keys: ParkingMutex::new(HashMap::new()),
            sessions: ParkingMutex::new(HashMap::new()),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        }
    }
}

#[derive(Clone, Default)]
pub struct AuthCache {
    inner: Arc<Inner>,
}

impl AuthCache {
    fn fresh<T>(e: &Entry<T>, epoch: u64) -> bool {
        e.epoch == epoch && e.at.elapsed() < TTL
    }

    fn counters_hit(&self) {
        self.inner.hits.fetch_add(1, Ordering::Relaxed);
    }

    fn counters_miss(&self) {
        self.inner.misses.fetch_add(1, Ordering::Relaxed);
    }

    /// 用户行(纪元**先取后查**:抓取期发生的推高令条目带旧纪元 ⇒ 下次必 miss,
    /// 不存在「新纪元包装旧数据」的竞态窗)。
    pub async fn user(
        &self,
        pool: &SqlitePool,
        user_id: &str,
    ) -> sqlx::Result<Option<Arc<UserRow>>> {
        let epoch = auth_epoch::current();
        if let Some(e) = self.inner.users.lock().get(user_id) {
            if Self::fresh(e, epoch) {
                self.counters_hit();
                return Ok(e.value.clone());
            }
        }
        self.counters_miss();
        let row = store::find_by_id(pool, user_id).await?.map(Arc::new);
        let mut m = self.inner.users.lock();
        if m.len() >= SOFT_CAP {
            m.retain(|_, e| Self::fresh(e, epoch));
        }
        if m.len() >= MAX_ENTRIES {
            m.clear();
        }
        m.insert(
            user_id.to_string(),
            Entry {
                value: row.clone(),
                at: Instant::now(),
                epoch,
            },
        );
        Ok(row)
    }

    /// 活跃密钥(按哈希;`Option` 负缓存 = 未知名探测不回源;超限清空有界)。
    pub async fn active_key(
        &self,
        pool: &SqlitePool,
        lookup: &dyn crate::credentials::CredentialLookup,
        key_hash: &str,
    ) -> sqlx::Result<Option<ActiveCredential>> {
        let epoch = auth_epoch::current();
        if let Some(e) = self.inner.keys.lock().get(key_hash) {
            if Self::fresh(e, epoch) {
                self.counters_hit();
                return Ok(e.value.clone());
            }
        }
        self.counters_miss();
        let value = lookup.find_active_by_hash(pool, key_hash).await?;
        let mut m = self.inner.keys.lock();
        if m.len() >= SOFT_CAP {
            m.retain(|_, e| Self::fresh(e, epoch));
        }
        if m.len() >= MAX_ENTRIES {
            m.clear();
        }
        m.insert(
            key_hash.to_string(),
            Entry {
                value: value.clone(),
                at: Instant::now(),
                epoch,
            },
        );
        Ok(value)
    }

    /// Session row by sid (revocation/expiry check on every JWT request).
    pub async fn session(
        &self,
        pool: &SqlitePool,
        sid: &str,
    ) -> sqlx::Result<Option<Arc<SessionRow>>> {
        let epoch = auth_epoch::current();
        if let Some(e) = self.inner.sessions.lock().get(sid) {
            if Self::fresh(e, epoch) {
                self.counters_hit();
                return Ok(e.value.clone());
            }
        }
        self.counters_miss();
        let row = hermes_router_identity_types::session_store::find(pool, sid)
            .await?
            .map(Arc::new);
        let mut m = self.inner.sessions.lock();
        if m.len() >= SOFT_CAP {
            m.retain(|_, e| Self::fresh(e, epoch));
        }
        if m.len() >= MAX_ENTRIES {
            m.clear();
        }
        m.insert(
            sid.to_string(),
            Entry {
                value: row.clone(),
                at: Instant::now(),
                epoch,
            },
        );
        Ok(row)
    }

    /// 运行期取证计数器(零点查判据;`/metrics` 消费与集成测试)。
    pub fn hit_count(&self) -> u64 {
        self.inner.hits.load(Ordering::Relaxed)
    }

    pub fn miss_count(&self) -> u64 {
        self.inner.misses.load(Ordering::Relaxed)
    }

    /// 驻留条目数(UNTRIBIUM_V1 F8 可观测面;`/metrics` gauges 消费)。
    pub fn users_len(&self) -> usize {
        self.inner.users.lock().len()
    }

    pub fn keys_len(&self) -> usize {
        self.inner.keys.lock().len()
    }

    pub fn sessions_len(&self) -> usize {
        self.inner.sessions.lock().len()
    }
}
