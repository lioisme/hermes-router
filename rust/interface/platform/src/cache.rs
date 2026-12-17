//! 通用 TTL 结果缓存(单飞重建)。
//!
//! 用途 = 匿名公开读面(如 `/api/v1/public/config`)的整响应缓存:TTL 内命中
//! 零 DB;过期后**一个**请求重建,其余等待同一份结果。重建期间持锁 —— 公开
//! 配置只有一份,并发重建没有收益。

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;

pub struct TtlCache<T> {
    value: ArcSwap<Option<T>>,
    built_at: tokio::sync::Mutex<Option<Instant>>,
    ttl: Duration,
}

impl<T: Clone + Send + Sync + 'static> TtlCache<T> {
    pub fn new(ttl: Duration) -> Self {
        Self {
            value: ArcSwap::from_pointee(None),
            built_at: tokio::sync::Mutex::new(None),
            ttl,
        }
    }

    /// 命中未过期值直接返回;否则单飞重建。
    pub async fn get_or_build<F, Fut, E>(&self, build: F) -> Result<T, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let mut at = self.built_at.lock().await;
        if let Some(built) = *at {
            if built.elapsed() < self.ttl {
                if let Some(value) = self.value.load().as_ref().as_ref() {
                    return Ok(value.clone());
                }
            }
        }
        let value = build().await?;
        self.value.store(Arc::new(Some(value.clone())));
        *at = Some(Instant::now());
        Ok(value)
    }

    /// 写后主动失效(下一次读重建)。
    pub async fn invalidate(&self) {
        self.value.store(Arc::new(None));
        *self.built_at.lock().await = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    use super::*;

    #[tokio::test]
    async fn rebuilds_once_per_ttl_and_after_invalidate() {
        let cache = TtlCache::new(Duration::from_millis(30));
        let builds = Arc::new(AtomicU32::new(0));
        let build = || {
            let builds = Arc::clone(&builds);
            async move {
                builds.fetch_add(1, Ordering::SeqCst);
                Ok::<_, ()>(builds.load(Ordering::SeqCst))
            }
        };
        assert_eq!(cache.get_or_build(build).await.unwrap(), 1);
        assert_eq!(cache.get_or_build(build).await.unwrap(), 1);
        assert_eq!(builds.load(Ordering::SeqCst), 1);
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(cache.get_or_build(build).await.unwrap(), 2);
        assert_eq!(builds.load(Ordering::SeqCst), 2);
        cache.invalidate().await;
        assert_eq!(cache.get_or_build(build).await.unwrap(), 3);
    }
}
