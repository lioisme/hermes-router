//! 会话与身份流的**持久化安全裁决**(TUNGSTEN_V1 批次一)。
//!
//! 业主令「严禁手写手搓 · 全量整改」(历史审计 A-01/A-02/B-01):
//! 三个此前由进程内状态承担**安全语义**的裁决面全部落表 —— 重启不丢失、
//! 多实例可共享,单实例内存实现全部退役:
//!
//! * **refresh jti 单次消费**(D1):`INSERT OR IGNORE` 原子判重,冲突 =
//!   重放(旧形态是进程内内存表,重启即清空 ⇒ 重启窗口内可重放一次);
//! * **账户级登录防爆破**(D3):失败计数 × 渐进延迟,键 = `sha256(用户名)`
//!   × `sha256(IP)`,零口令材料落库(旧:仅 per-IP 节流,分布式 IP 可对
//!   单账户慢速撞库);
//! * **身份域 OAuth 在途流**(D4):state 哈希主键 + 单次消费 + PKCE verifier
//!   密文落库(AAD 域 `hermes-router:oauthstate:{state_hash}`,R9;旧:双重提交
//!   cookie 唯一腿 / 进程内 DashMap,均无跨重启语义)。
//!
//! 所有时间参数由调用方以 epoch 整数秒传入(V2/R13:本模块零时钟读取)。

use hermes_core_primitives::crypto;
use sqlx::SqlitePool;

use crate::AccountResult;

// ─── 1. refresh jti 单次消费(D1)────────────────────────────────────────────

// ─── 1. refresh 会话(IRIDIUM_V1 D1.1:无状态化)────────────────────────────
//
// 旧形 `consume_refresh_jti` / `purge_expired_refresh_jtis` 已**物理删除**:
// refresh token 单次消费要求服务端逐会话记账,与业主令③「无状态服务器不负责、
// 不感知会话」直接冲突,且「先消费后校验」把校验期任何失败放大为永久会话死亡
// (IR-A02)。现行模型 = 自包含 refresh + 账户级 `token_version` 全域吊销。
// 2026-12-13: `user_sessions` 取代 used_refresh_jti;该表已在 schema 32 删除。

// ─── 2. 账户级登录防爆破(D3)────────────────────────────────────────────────

fn username_hash(username: &str) -> String {
    crypto::sha256_hex(username.trim().to_lowercase().as_bytes())
}

fn ip_hash(ip: &str) -> String {
    crypto::sha256_hex(ip.trim().as_bytes())
}

/// 登录失败计数的滚动窗(秒)。IRIDIUM_V1 D1.6(IR-A05/IR-A21):旧形
/// `fail_count` 只增不减、永不清理 ⇒ 历史高计数行让用户此后输错一次即进
/// 最长 600s 拒绝窗,且**重启不修复**(落库)。现改为 24h 滚动窗:窗口外的
/// 失败不参与计数,窗口外的行由维护闸删除。
pub const LOGIN_THROTTLE_WINDOW_SECS: i64 = hermes_core_primitives::time::DAY_SECS;

/// 记录一次登录失败(原子自增;窗口外重开新计数)。
/// 未知账号同样入账(键 = 提交标识的哈希,不泄露账号存在性)。
pub async fn record_login_failure(
    pool: &SqlitePool,
    username: &str,
    ip: &str,
    now: i64,
) -> AccountResult<i64> {
    sqlx::query(
        "INSERT INTO login_throttle (username_hash, ip_hash, fail_count, last_fail_at) \
         VALUES (?, ?, 1, ?) \
         ON CONFLICT(username_hash, ip_hash) \
         DO UPDATE SET \
           fail_count = CASE \
             WHEN excluded.last_fail_at - login_throttle.last_fail_at > ?4 THEN 1 \
             ELSE login_throttle.fail_count + 1 END, \
           last_fail_at = excluded.last_fail_at",
    )
    .bind(username_hash(username))
    .bind(ip_hash(ip))
    .bind(now)
    .bind(LOGIN_THROTTLE_WINDOW_SECS)
    .execute(pool)
    .await?;
    Ok(login_fail_count(pool, username, ip).await?.unwrap_or(1))
}

/// 当前失败计数(无行 = 0)。
pub async fn login_fail_count(
    pool: &SqlitePool,
    username: &str,
    ip: &str,
) -> AccountResult<Option<i64>> {
    let row: Option<i64> = sqlx::query_scalar(
        "SELECT fail_count FROM login_throttle \
         WHERE username_hash = ? AND ip_hash = ?",
    )
    .bind(username_hash(username))
    .bind(ip_hash(ip))
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// 清扫滚动窗外的失败计数行(装配层 60s 维护闸;行数 = 清扫量)。
pub async fn purge_expired_login_throttle(pool: &SqlitePool, now: i64) -> AccountResult<u64> {
    let result = sqlx::query("DELETE FROM login_throttle WHERE last_fail_at < ?")
        .bind(now - LOGIN_THROTTLE_WINDOW_SECS)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// 成功登录后清零(删除计数行)。
pub async fn clear_login_failures(
    pool: &SqlitePool,
    username: &str,
    ip: &str,
) -> AccountResult<()> {
    sqlx::query("DELETE FROM login_throttle WHERE username_hash = ? AND ip_hash = ?")
        .bind(username_hash(username))
        .bind(ip_hash(ip))
        .execute(pool)
        .await?;
    Ok(())
}

/// 当前应拒绝的剩余延迟(秒)。`0` = 放行。
///
/// 渐进延迟(OWASP ASR:凭据填充的账户维度对策):失败次数达到
/// `max_fails` 后,拒绝窗 = `min(15 × 2^(fails - max_fails), max_delay)`,
/// 自最近一次失败时刻起算。**延迟式而非硬锁** —— 攻击者无法用错误密码把
/// 受害者锁在门外(自我 DoS 面),只能拖慢其尝试速率。
/// `max_fails = 0` = 管理员关闭本闸(恒 0)。
///
/// SILICON_V1 D7/V272:步长基数 `base_delay_secs` 由**设置键**传入
/// (`login_throttle_base_delay_secs`,缺省 15)—— 旧形态是本模块里的裸常量
/// `THROTTLE_BASE_DELAY_SECS = 15`,它决定对外行为却不可见不可改。
pub async fn login_throttle_delay_secs(
    pool: &SqlitePool,
    username: &str,
    ip: &str,
    max_fails: i64,
    max_delay_secs: i64,
    base_delay_secs: i64,
    now: i64,
) -> AccountResult<i64> {
    if max_fails <= 0 || base_delay_secs <= 0 {
        return Ok(0);
    }
    let Some(row): Option<(i64, i64)> = sqlx::query_as(
        "SELECT fail_count, last_fail_at FROM login_throttle \
         WHERE username_hash = ? AND ip_hash = ?",
    )
    .bind(username_hash(username))
    .bind(ip_hash(ip))
    .fetch_optional(pool)
    .await?
    else {
        return Ok(0);
    };
    let (fails, last_fail_at) = row;
    if fails < max_fails {
        return Ok(0);
    }
    let over = fails.saturating_sub(max_fails);
    let delay = base_delay_secs
        .saturating_mul(1i64 << over.min(16))
        .min(max_delay_secs.max(0));
    let elapsed = now.saturating_sub(last_fail_at);
    Ok(delay.saturating_sub(elapsed).max(0))
}

// ─── 3. 身份域 OAuth 在途流(D4)──────────────────────────────────────────────

const OAUTH_STATE_AAD_PREFIX: &str = "hermes-router:oauthstate:";

/// 在途流裁决结果(呈现层映射稳定码;`Unknown` 含从未签发/已消费)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OAuthStateOutcome {
    /// 有效且本次消费成功(行已删除 = 单次消费)。`verifier` = 解密后的
    /// PKCE code_verifier。
    Valid { mode: String, verifier: String },
    /// 无此 state(从未签发 / 已消费 / 已被清扫)。
    Unknown,
    /// 已过期(TTL 服务端判定,PALLADIUM V86 行为契约保持)。
    Expired,
    /// 提供方不一致(跨平台挪用同一枚 state;同样即焚)。
    Mismatch,
}

/// 登记一次授权发起(state 哈希主键;verifier 以主密钥密封)。
#[allow(clippy::too_many_arguments)]
pub async fn issue_oauth_state(
    pool: &SqlitePool,
    state_hash: &str,
    provider: &str,
    mode: &str,
    user_id: Option<&str>,
    verifier: &str,
    master_key: &str,
    ttl_secs: i64,
    now: i64,
) -> AccountResult<()> {
    let cipher = crypto::seal(
        master_key,
        &format!("{OAUTH_STATE_AAD_PREFIX}{state_hash}"),
        verifier.as_bytes(),
    )
    .map_err(|_| sqlx::Error::Protocol("oauth state verifier seal failed".into()))?;
    sqlx::query(
        "INSERT INTO oauth_states (state_hash, provider, mode, user_id, verifier, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?) \
         ON CONFLICT(state_hash) DO UPDATE SET \
           provider = excluded.provider, mode = excluded.mode, user_id = excluded.user_id, \
           verifier = excluded.verifier, expires_at = excluded.expires_at",
    )
    .bind(state_hash)
    .bind(provider)
    .bind(mode)
    .bind(user_id)
    .bind(cipher)
    .bind(now.saturating_add(ttl_secs))
    .execute(pool)
    .await?;
    Ok(())
}

/// 回调期消费:**以服务端记录为唯一权威**。命中即删(单次消费;跨平台挪用/
/// 过期同样即焚,与 PALLADIUM D10b 语义一致),verifier 解密后随 `Valid` 返回。
/// `oauth_states` 的 RETURNING 行形状:provider, mode, user_id, verifier 密文, expires_at。
type OAuthStateRow = (String, String, Option<String>, Vec<u8>, i64);

pub async fn consume_oauth_state(
    pool: &SqlitePool,
    state_hash: &str,
    provider: &str,
    master_key: &str,
    now: i64,
) -> AccountResult<OAuthStateOutcome> {
    let row: Option<OAuthStateRow> = sqlx::query_as(
        "DELETE FROM oauth_states WHERE state_hash = ? \
         RETURNING provider, mode, user_id, verifier, expires_at",
    )
    .bind(state_hash)
    .fetch_optional(pool)
    .await?;
    let Some((row_provider, mode, _user_id, verifier_cipher, expires_at)) = row else {
        return Ok(OAuthStateOutcome::Unknown);
    };
    if expires_at <= now {
        return Ok(OAuthStateOutcome::Expired);
    }
    if row_provider != provider {
        return Ok(OAuthStateOutcome::Mismatch);
    }
    let verifier = crypto::open(
        master_key,
        &format!("{OAUTH_STATE_AAD_PREFIX}{state_hash}"),
        &verifier_cipher,
    )
    .map_err(|_| sqlx::Error::Protocol("oauth state verifier open failed".into()))?;
    Ok(OAuthStateOutcome::Valid { mode, verifier })
}

/// 清扫过期在途流(装配层 60s 维护闸;返回清扫行数)。
pub async fn purge_expired_oauth_states(pool: &SqlitePool, now: i64) -> AccountResult<u64> {
    let result = sqlx::query("DELETE FROM oauth_states WHERE expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::SqlitePool::connect(&format!(
            "sqlite://{}/test.db?mode=rwc",
            dir.path().display()
        ))
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS oauth_states (\
             state_hash TEXT PRIMARY KEY, provider TEXT NOT NULL, \
             mode TEXT NOT NULL CHECK (mode IN ('login','link')), user_id TEXT, \
             verifier TEXT NOT NULL, expires_at INTEGER NOT NULL); \
             CREATE TABLE IF NOT EXISTS login_throttle (\
             username_hash TEXT NOT NULL, ip_hash TEXT NOT NULL, \
             fail_count INTEGER NOT NULL DEFAULT 0, last_fail_at INTEGER NOT NULL, \
             PRIMARY KEY (username_hash, ip_hash));",
        )
        .execute(&pool)
        .await
        .unwrap();
        (pool, dir)
    }

    // ── D3:账户级渐进延迟 ───────────────────────────────────────────────────

    #[tokio::test]
    async fn login_throttle_progressive_delay_kicks_in_after_threshold() {
        let (pool, _dir) = pool().await;
        for i in 0..5 {
            record_login_failure(&pool, "alice", "203.0.113.9", 1_000 + i)
                .await
                .unwrap();
        }
        // 第 5 次失败(最近一次 @1004)后:延迟生效,剩余窗随 elapsed 衰减
        assert_eq!(
            login_throttle_delay_secs(&pool, "alice", "203.0.113.9", 5, 600, 15, 1_004)
                .await
                .unwrap(),
            15
        );
        assert_eq!(
            login_throttle_delay_secs(&pool, "alice", "203.0.113.9", 5, 600, 15, 1_010)
                .await
                .unwrap(),
            9
        );
        // 未达阈值前:恒 0
        assert_eq!(
            login_throttle_delay_secs(&pool, "bob", "203.0.113.9", 5, 600, 15, 1_010)
                .await
                .unwrap(),
            0
        );
        // 延迟窗过后:放行
        assert_eq!(
            login_throttle_delay_secs(&pool, "alice", "203.0.113.9", 5, 600, 15, 1_100)
                .await
                .unwrap(),
            0
        );
        // 成功清零
        clear_login_failures(&pool, "alice", "203.0.113.9")
            .await
            .unwrap();
        assert_eq!(
            login_throttle_delay_secs(&pool, "alice", "203.0.113.9", 5, 600, 15, 1_011)
                .await
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn login_throttle_respects_max_delay_and_off_switch() {
        let (pool, _dir) = pool().await;
        for i in 0..20 {
            record_login_failure(&pool, "carol", "10.0.0.1", 1_000 + i)
                .await
                .unwrap();
        }
        // 指数步长封顶于 max_delay(20 次失败,over=15 ⇒ 15×2^15 ≫ 600;上限生效)
        assert_eq!(
            login_throttle_delay_secs(&pool, "carol", "10.0.0.1", 5, 600, 15, 1_019)
                .await
                .unwrap(),
            600
        );
        // 延迟窗随 elapsed 衰减(600 - elapsed(81) = 519)
        assert_eq!(
            login_throttle_delay_secs(&pool, "carol", "10.0.0.1", 5, 600, 15, 1_100)
                .await
                .unwrap(),
            519
        );
        // 管理员关闭(max_fails = 0)恒放行
        assert_eq!(
            login_throttle_delay_secs(&pool, "carol", "10.0.0.1", 0, 600, 15, 1_100)
                .await
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn login_throttle_keys_isolate_username_and_ip() {
        let (pool, _dir) = pool().await;
        record_login_failure(&pool, "dave", "10.0.0.2", 1_000)
            .await
            .unwrap();
        record_login_failure(&pool, "dave", "10.0.0.3", 1_000)
            .await
            .unwrap();
        // 同用户异 IP 各自计数(哈希键隔离;IP 维度防误伤共享出口场景,
        // 用户维度防分布式 IP 撞库 —— 两轴相交才计延迟)
        assert_eq!(
            login_fail_count(&pool, "dave", "10.0.0.2").await.unwrap(),
            Some(1)
        );
        assert_eq!(
            login_fail_count(&pool, "dave", "10.0.0.3").await.unwrap(),
            Some(1)
        );
        // 用户名大小写归一(与登录查找同口径)
        assert_eq!(
            login_fail_count(&pool, "DAVE", "10.0.0.2").await.unwrap(),
            Some(1)
        );
    }

    // ── D4:OAuth 在途流持久化 + PKCE verifier 密文 ──────────────────────────

    #[tokio::test]
    async fn oauth_state_single_use_with_provider_and_expiry_enforced() {
        let (pool, _dir) = pool().await;
        let key = "ab".repeat(32); // 64 hex = 32B 主密钥(shared::crypto 三档派生)
        issue_oauth_state(
            &pool,
            "h1",
            "github",
            "login",
            None,
            "verifier-1",
            &key,
            600,
            1_000,
        )
        .await
        .unwrap();
        // 跨平台挪用 = Mismatch 且即焚
        assert_eq!(
            consume_oauth_state(&pool, "h1", "gitlab", &key, 1_100)
                .await
                .unwrap(),
            OAuthStateOutcome::Mismatch
        );
        assert_eq!(
            consume_oauth_state(&pool, "h1", "github", &key, 1_100)
                .await
                .unwrap(),
            OAuthStateOutcome::Unknown
        );
        // 过期 = Expired(服务端判定,V86)
        issue_oauth_state(
            &pool,
            "h2",
            "github",
            "link",
            Some("u1"),
            "verifier-2",
            &key,
            600,
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(
            consume_oauth_state(&pool, "h2", "github", &key, 1_700)
                .await
                .unwrap(),
            OAuthStateOutcome::Expired
        );
        // 有效消费回带 mode + 解密 verifier
        issue_oauth_state(
            &pool,
            "h3",
            "github",
            "login",
            None,
            "verifier-3",
            &key,
            600,
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(
            consume_oauth_state(&pool, "h3", "github", &key, 1_100)
                .await
                .unwrap(),
            OAuthStateOutcome::Valid {
                mode: "login".into(),
                verifier: "verifier-3".into()
            }
        );
        // 单次消费:第二回 Unknown
        assert_eq!(
            consume_oauth_state(&pool, "h3", "github", &key, 1_100)
                .await
                .unwrap(),
            OAuthStateOutcome::Unknown
        );
        // 清扫
        issue_oauth_state(&pool, "h4", "github", "login", None, "v", &key, 600, 1_000)
            .await
            .unwrap();
        assert_eq!(purge_expired_oauth_states(&pool, 2_000).await.unwrap(), 1);
    }
}
