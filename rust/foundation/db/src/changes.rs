//! Post-commit invalidations. A watch version is a dirty bit per receiver, not an event log.
use crate::Pool;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use tokio::sync::watch;

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub enum Topic {
    Calls,
    Wallet,
    Credentials,
}

#[derive(Clone, Eq, Hash, PartialEq)]
pub enum Scope {
    User(Topic, String),
    Admin(Topic),
    Instance(i64),
    AccountRevoked(String),
    SessionRevoked(String),
}

// Pool clones share the same options address; the subscription keeps it alive, not checked out.
type Key = (usize, Scope);
static WATCHES: LazyLock<Mutex<HashMap<Key, watch::Sender<()>>>> = LazyLock::new(Default::default);

pub struct Subscription {
    // Fields drop in declaration order: unregister only after the receiver is gone.
    receiver: watch::Receiver<()>,
    _registration: Registration,
}

struct Registration {
    pool: Pool,
    scope: Scope,
}

fn pool_id(pool: &Pool) -> usize {
    std::ptr::from_ref(pool.options()).addr()
}

pub fn subscribe(pool: &Pool, scope: Scope) -> Subscription {
    let receiver = WATCHES
        .lock()
        .unwrap()
        .entry((pool_id(pool), scope.clone()))
        .or_insert_with(|| watch::channel(()).0)
        .subscribe();
    Subscription {
        receiver,
        _registration: Registration {
            pool: pool.clone(),
            scope,
        },
    }
}

impl Subscription {
    pub async fn changed(&mut self) {
        self.receiver.changed().await.expect("subscription is live");
    }

    pub fn pending(&self) -> bool {
        self.receiver.has_changed().unwrap_or(true)
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let mut watches = WATCHES.lock().unwrap();
        let key = (pool_id(&self.pool), self.scope.clone());
        if watches.get(&key).is_some_and(watch::Sender::is_closed) {
            watches.remove(&key);
        }
    }
}

pub fn notify(pool: &Pool, scope: Scope) {
    if let Some(tx) = WATCHES.lock().unwrap().get(&(pool_id(pool), scope)) {
        tx.send_replace(());
    }
}

fn list(pool: &Pool, topic: Topic, user: &str, instance: Option<i64>) {
    let watches = WATCHES.lock().unwrap();
    if watches.is_empty() {
        return;
    }
    let wake = |scope| {
        if let Some(tx) = watches.get(&(pool_id(pool), scope)) {
            tx.send_replace(());
        }
    };
    wake(Scope::Admin(topic));
    if !user.is_empty() {
        wake(Scope::User(topic, user.to_owned()));
    }
    if let Some(id) = instance {
        wake(Scope::Instance(id));
    }
}

pub fn calls(pool: &Pool, user: &str) {
    list(pool, Topic::Calls, user, None);
}

pub fn wallet(pool: &Pool, user: &str) {
    list(pool, Topic::Wallet, user, None);
}

pub fn credentials(pool: &Pool, user: &str, instance: i64) {
    list(pool, Topic::Credentials, user, Some(instance));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn last_drop_unregisters_only_its_pool_and_scope() {
        let pool = Pool::connect_lazy("sqlite::memory:").unwrap();
        let other = Pool::connect_lazy("sqlite::memory:").unwrap();
        let scope = Scope::Instance(42);
        let key = (pool_id(&pool), scope.clone());
        let first = subscribe(&pool, scope.clone());
        let second = subscribe(&pool.clone(), scope.clone());
        let unrelated = subscribe(&other, scope);
        let wrong_instance = subscribe(&pool, Scope::Instance(43));
        drop(first);
        credentials(&pool, "owner", 42);
        assert!(second.pending());
        assert!(!unrelated.pending() && !wrong_instance.pending());
        drop(second);
        assert!(!WATCHES.lock().unwrap().contains_key(&key));
    }
}
