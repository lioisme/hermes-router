//! 无缓存直通：公共配置由每次请求从数据库重建。

use std::marker::PhantomData;
use std::time::Duration;

pub struct TtlCache<T> {
    _marker: PhantomData<T>,
}

impl<T: Clone + Send + Sync + 'static> TtlCache<T> {
    pub fn new(_ttl: Duration) -> Self {
        Self {
            _marker: PhantomData,
        }
    }

    pub async fn get_or_build<F, Fut, E>(&self, build: F) -> Result<T, E>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, E>>,
    {
        build().await
    }

    pub async fn invalidate(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn always_rebuilds() {
        let cache = TtlCache::new(Duration::from_secs(30));
        let first = cache
            .get_or_build(|| async { Ok::<_, ()>(1u32) })
            .await
            .unwrap();
        let second = cache
            .get_or_build(|| async { Ok::<_, ()>(2u32) })
            .await
            .unwrap();
        assert_eq!((first, second), (1, 2));
    }
}
