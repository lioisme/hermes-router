//! Idempotency-Key 存储(STACK_V1 S1.3;P3 行业约定):资金/状态类写接口的客户端重试安全。
//!
//! 语义:
//! * 同 (user, scope, key) 首次出现 → `Fresh`(预留行随业务写同事务落库);
//! * 同键同指纹且已有响应 → `Replay`(原样回放 status + body,业务零重执行);
//! * 同键异指纹 → `Conflict`(呈现层 409 `idempotency_key_conflict`)。
//!
//! 原子性:预留与完成在同一 `BEGIN IMMEDIATE` 事务内 ⇒ SQLite 单写者序列化下
//! 不存在「进行中」可见中间态;业务失败整体回滚(预留行随之消失),失败响应
//! 不入缓存 —— 重试安全重执行(失败未产生副作用)。
//!
//! 保留期 24h([`purge_expired`],bootstrap 维护循环逐小时清理)。

use hermes_core_data::TimeStamp;
use hermes_core_primitives::crypto::sha256_hex;
use serde_json::Value;
use sqlx::{SqliteConnection, SqlitePool};

/// 管理员钱包调整(`POST /admin/users/{id}/wallet/adjust`)
pub const SCOPE_WALLET_ADJUST: &str = "wallet_adjust";
/// 兑换码核销(GERMANIUM_V1 V-019 补账:AGENTS 早已声明「资金类写接口带幂等键」,
/// 本端点是唯一的漏网者 —— 声明与实现自此一致)
pub const SCOPE_REDEEM: &str = "wallet_redeem";
/// BISMUTH_V1:充值单创建(幂等键必填;防双击双单)
pub const SCOPE_PAYMENT_CREATE: &str = "payment_create";
/// FERRUM_V1 D7:提现申请(`POST /v1/wallet/withdrawals`;防双击双单,
/// 与单活动单唯一索引双保险)
pub const SCOPE_WITHDRAW: &str = "wallet_withdraw";
/// RADON_V1 D7:用户实例凭据提交(重复返回同一 provider_credential_id)。
pub const SCOPE_CREDENTIAL_SUBMIT: &str = "provider_credential_submit";

/// 过期保留期(秒):键重放窗口 24h,超期可安全复用(响应早已返回客户端)。
pub const RETENTION_SECS: i64 = 24 * 3600;

/// 键头长度上限(字符)。
pub const MAX_KEY_CHARS: usize = 200;

/// 幂等键 + 请求指纹(呈现层解析装配;db 层零 axum 依赖)。
#[derive(Debug, Clone)]
pub struct IdempotencyKey {
    key: String,
    fingerprint: String,
}

impl IdempotencyKey {
    /// 从 `Idempotency-Key` 头装配(header 值由调用方 `to_str()` 提供)。
    /// 缺失/空 = `Ok(None)`(既有行为,零兼容负担);超长 = Err 稳定码文案。
    pub fn from_parts(
        header: Option<&str>,
        method: &str,
        path: &str,
        canonical_body: &str,
    ) -> Result<Option<Self>, &'static str> {
        let Some(raw) = header.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        if raw.chars().count() > MAX_KEY_CHARS {
            return Err("invalid_idempotency_key");
        }
        Ok(Some(Self {
            key: raw.to_string(),
            fingerprint: Self::fingerprint(method, path, canonical_body),
        }))
    }

    /// 请求指纹 = SHA-256(`method + path + 规范化请求体序列`)。路径入指纹
    /// ⇒ 同键打向不同资源必冲突(防跨实体误回放);body 用调用方规范化序列
    /// (serde_json Value `to_string`,preserve_order 下确定性)。
    pub fn fingerprint(method: &str, path: &str, canonical_body: &str) -> String {
        sha256_hex(format!("{method} {path} {canonical_body}").as_bytes())
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn request_fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

/// [`begin`] 结果:首次 / 回放 / 冲突。
#[derive(Debug)]
pub enum BeginOutcome {
    /// 首次出现:预留行已插入(待业务写完成后 [`complete`])
    Fresh,
    /// 同键同指纹且已有响应:原样回放
    Replay { status: u16, body: Value },
    /// 同键异指纹:呈现层 409 `idempotency_key_conflict`
    Conflict,
}

/// 事务内幂等预留(必须与业务写同一事务,`conn` 为 `&mut *tx`)。
pub async fn begin(
    conn: &mut SqliteConnection,
    user_id: &str,
    scope: &str,
    key: &str,
    fingerprint: &str,
    now: TimeStamp,
) -> sqlx::Result<BeginOutcome> {
    let row: Option<(String, Option<i64>, Option<String>)> = sqlx::query_as(
        "SELECT fingerprint, response_status, response_body FROM idempotency_keys \
         WHERE user_id = ? AND scope = ? AND key = ?",
    )
    .bind(user_id)
    .bind(scope)
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?;
    match row {
        Some((fp, status, body)) => {
            if fp != fingerprint {
                return Ok(BeginOutcome::Conflict);
            }
            match (status, body) {
                (Some(s), Some(b)) => {
                    let parsed = serde_json::from_str(&b).unwrap_or(Value::Null);
                    Ok(BeginOutcome::Replay {
                        status: u16::try_from(s).unwrap_or(200),
                        body: parsed,
                    })
                }
                // 防御臂:预留行无响应 = 历史进程崩溃残片(正常路径预留与
                // 完成同事务提交,此态不可见)→ 清残片按首次重执行
                _ => {
                    sqlx::query(
                        "DELETE FROM idempotency_keys WHERE user_id = ? AND scope = ? AND key = ?",
                    )
                    .bind(user_id)
                    .bind(scope)
                    .bind(key)
                    .execute(&mut *conn)
                    .await?;
                    insert_fresh(conn, user_id, scope, key, fingerprint, now).await?;
                    Ok(BeginOutcome::Fresh)
                }
            }
        }
        None => insert_fresh(conn, user_id, scope, key, fingerprint, now).await,
    }
}

async fn insert_fresh(
    conn: &mut SqliteConnection,
    user_id: &str,
    scope: &str,
    key: &str,
    fingerprint: &str,
    now: TimeStamp,
) -> sqlx::Result<BeginOutcome> {
    sqlx::query(
        "INSERT INTO idempotency_keys \
         (user_id, scope, key, fingerprint, response_status, response_body, created_at) \
         VALUES (?, ?, ?, ?, NULL, NULL, ?)",
    )
    .bind(user_id)
    .bind(scope)
    .bind(key)
    .bind(fingerprint)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(BeginOutcome::Fresh)
}

/// 业务写成功后缓存响应(与业务写同事务;失败路径不调用 —— 事务整体回滚,
/// 预留行消失,重试安全重执行)。
pub async fn complete(
    conn: &mut SqliteConnection,
    user_id: &str,
    scope: &str,
    key: &str,
    status: u16,
    body: &Value,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE idempotency_keys SET response_status = ?, response_body = ? \
         WHERE user_id = ? AND scope = ? AND key = ?",
    )
    .bind(i64::from(status))
    .bind(body.to_string())
    .bind(user_id)
    .bind(scope)
    .bind(key)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 过期清理(维护循环;返回清理行数)。
pub async fn purge_expired(pool: &SqlitePool, now: TimeStamp) -> sqlx::Result<u64> {
    let res = sqlx::query("DELETE FROM idempotency_keys WHERE created_at < ?")
        .bind(now.epoch() - RETENTION_SECS)
        .execute(pool)
        .await?;
    Ok(res.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn tx_pool() -> SqlitePool {
        // 独立内存库:建表走迁移路径之外的等价 DDL(单测免迁移装配)
        sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(":memory:")
            .await
            .unwrap()
    }

    async fn create_table(pool: &SqlitePool) {
        sqlx::query(
            "CREATE TABLE idempotency_keys (\
             id INTEGER PRIMARY KEY, user_id TEXT NOT NULL, scope TEXT NOT NULL, \
             key TEXT NOT NULL, fingerprint TEXT NOT NULL, response_status INTEGER, \
             response_body TEXT, created_at INTEGER NOT NULL, \
             UNIQUE(user_id, scope, key))",
        )
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn fresh_replay_conflict_lifecycle() {
        let pool = tx_pool().await;
        create_table(&pool).await;
        let mut conn = pool.acquire().await.unwrap();
        let now = TimeStamp::now();

        let fp1 = IdempotencyKey::fingerprint("POST", "/p", r#"{"cycle":"monthly"}"#);
        // 首次:Fresh(预留行落库)
        let out = begin(&mut conn, "u1", SCOPE_WALLET_ADJUST, "k1", &fp1, now)
            .await
            .unwrap();
        assert!(matches!(out, BeginOutcome::Fresh));
        // 完成:缓存响应
        complete(
            &mut conn,
            "u1",
            SCOPE_WALLET_ADJUST,
            "k1",
            200,
            &serde_json::json!({"id": 7}),
        )
        .await
        .unwrap();
        // 同键同指纹:Replay 原响应
        let out = begin(&mut conn, "u1", SCOPE_WALLET_ADJUST, "k1", &fp1, now)
            .await
            .unwrap();
        match out {
            BeginOutcome::Replay { status, body } => {
                assert_eq!(status, 200);
                assert_eq!(body["id"], 7);
            }
            other => panic!("expected replay, got {other:?}"),
        }
        // 同键异指纹:Conflict
        let fp2 = IdempotencyKey::fingerprint("POST", "/p", r#"{"cycle":"yearly"}"#);
        let out = begin(&mut conn, "u1", SCOPE_WALLET_ADJUST, "k1", &fp2, now)
            .await
            .unwrap();
        assert!(matches!(out, BeginOutcome::Conflict));
        // 同键不同用户:互不影响(隔离)
        let out = begin(&mut conn, "u2", SCOPE_WALLET_ADJUST, "k1", &fp1, now)
            .await
            .unwrap();
        assert!(matches!(out, BeginOutcome::Fresh));
    }

    #[tokio::test]
    async fn incomplete_row_defensively_recycled() {
        let pool = tx_pool().await;
        create_table(&pool).await;
        let mut conn = pool.acquire().await.unwrap();
        let now = TimeStamp::now();
        let fp = IdempotencyKey::fingerprint("POST", "/p", "{}");
        // 模拟崩溃残片:预留行无响应、指纹与本次请求一致(正常路径不可见)
        sqlx::query(
            "INSERT INTO idempotency_keys (user_id, scope, key, fingerprint, created_at) \
             VALUES ('u', 's', 'k', ?1, 1)",
        )
        .bind(&fp)
        .execute(&mut *conn)
        .await
        .unwrap();
        // 同指纹命中残片 → 防御性回收按 Fresh
        let out = begin(&mut conn, "u", "s", "k", &fp, now).await.unwrap();
        assert!(matches!(out, BeginOutcome::Fresh));
    }

    #[tokio::test]
    async fn purge_expired_removes_only_stale() {
        let pool = tx_pool().await;
        create_table(&pool).await;
        let fp = IdempotencyKey::fingerprint("POST", "/p", "{}");
        {
            let mut conn = pool.acquire().await.unwrap();
            // 一行 25h 前,一行刚刚
            begin(
                &mut conn,
                "u",
                "s",
                "old",
                &fp,
                TimeStamp(TimeStamp::now().epoch() - 25 * 3600),
            )
            .await
            .unwrap();
            begin(&mut conn, "u", "s", "new", &fp, TimeStamp::now())
                .await
                .unwrap();
        } // 释放唯一连接,给 purge / 断言查询让位(max_connections = 1)
        let purged = purge_expired(&pool, TimeStamp::now()).await.unwrap();
        assert_eq!(purged, 1);
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM idempotency_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn header_parsing_trims_and_caps() {
        assert!(IdempotencyKey::from_parts(None, "POST", "/p", "{}")
            .unwrap()
            .is_none());
        assert!(IdempotencyKey::from_parts(Some("   "), "POST", "/p", "{}")
            .unwrap()
            .is_none());
        let k = IdempotencyKey::from_parts(Some("  abc-1  "), "POST", "/p", "{}")
            .unwrap()
            .unwrap();
        assert_eq!(k.key(), "abc-1");
        let long = "x".repeat(MAX_KEY_CHARS + 1);
        assert_eq!(
            IdempotencyKey::from_parts(Some(&long), "POST", "/p", "{}").unwrap_err(),
            "invalid_idempotency_key"
        );
    }
}
