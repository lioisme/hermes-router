//! 邮件**事务性 outbox**(TUNGSTEN_V1 D17;历史审计 B-03)。
//!
//! 旧形态:`tokio::spawn(mailer.send_code(..))` fire-and-forget,失败仅记日志
//! —— 发送失败即永久丢失(用户只能手动重发)。outbox 语义:
//! * **同事务入队**:业务写路径(注册/换绑/忘记密码)在响应前落行;
//! * **退避重投**:worker 逐行投递,失败按 `min(60 × 2^attempts, 3600)` 秒
//!   退避重排,5 次后置 `dead`(管理面可见);
//! * **载荷密封**:投递载荷(收件人 + 验证码明文 + 文案参数)以主密钥
//!   AES-256-GCM 密文落库(AAD `hermes-router:mailoutbox:{id}`,R9)—— 验证码
//!   明文不得以可核验形态暴露给 DB 读取面(email_verifications 只存哈希)。
//!
//! 组合(渲染)仍在投递期由 `Mailer::send_code` 承担 —— 本模块只搬运
//! 「渲染所需的运行时参数」,不复制文案逻辑(PALLADIUM D7′ 同源纪律)。
//! 所有时间参数由调用方以 epoch 整数秒传入(V2/R13)。

use hermes_core_primitives::crypto;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::mailer::{Locale, Mailer};
use crate::verification::CodePurpose;
// 错误类型仅在下方测试替身里构造(生产腿经 `AccountResult` 上抛)⇒ 按 cfg 引入,
// 免得为非生产代码留一条常开的 `use`。
#[cfg(test)]
use crate::AccountError;
use crate::AccountResult;

/// AAD 域前缀(域单源;TG06/D6:主密钥轮换域注册制引用此常量 —— 禁两处手搓)。
pub const PAYLOAD_AAD_PREFIX: &str = "hermes-router:mailoutbox:";
/// 退避基数(秒):第 N 次失败后 `60 × 2^N`,封顶 [`MAX_RETRY_SECS`]。
const BASE_RETRY_SECS: i64 = 60;
const MAX_RETRY_SECS: i64 = 3_600;
/// 死信阈值:第 5 次投递失败后置 `dead`(管理面可见,不再自动重试)。
const MAX_ATTEMPTS: i64 = 5;
/// 终态行保留窗(7 天)—— 单源:`maintenance::mail_outbox_purge` 与
/// `DELETE /admin/mail-outbox/purge` 同吃此值(禁两处各写一份 7*86400)。
pub const TERMINAL_RETAIN_SECS: i64 = 7 * hermes_core_primitives::time::DAY_SECS;

/// 一次待投递的验证码邮件(渲染参数;组合在投递期完成)。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeMailPayload {
    pub to: String,
    pub code: String,
    pub purpose: String,
    pub locale: String,
    pub brand: String,
    pub ttl_secs: i64,
    /// RUTHENIUM_V1 D4/V90:品牌色(入队时冻结,与 brand/ttl 同点;
    /// `#[serde(default)]` = 旧载荷零兼容,空串 = 出厂色)。
    #[serde(default)]
    pub brand_color: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxStatus {
    Queued,
    Sent,
    Dead,
}

impl OutboxStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Sent => "sent",
            Self::Dead => "dead",
        }
    }
}

/// 入队一行(密文载荷;`next_attempt_at = now` = 立即可投)。
pub async fn enqueue_code(
    pool: &SqlitePool,
    master_key: &str,
    payload: &CodeMailPayload,
    now: i64,
) -> AccountResult<String> {
    let plain = serde_json::to_string(payload)
        .map_err(|_| sqlx::Error::Protocol("mail outbox payload serialize failed".into()))?;
    let id = uuid::Uuid::now_v7().simple().to_string();
    let cipher = crypto::seal(
        master_key,
        &format!("{PAYLOAD_AAD_PREFIX}{id}"),
        plain.as_bytes(),
    )
    .map_err(|_| sqlx::Error::Protocol("mail outbox payload seal failed".into()))?;
    // UNTRISEPTIUM_V1 令⑤:收件地址落明文运维列(收件人不是凭证分级物;
    // 验证码仍只住密文载荷) —— 投递记录表据此可读。
    sqlx::query(
        "INSERT INTO mail_outbox (id, payload, status, attempts, next_attempt_at, created_at, to_addr) \
         VALUES (?, ?, 'queued', 0, ?, ?, ?)",
    )
    .bind(&id)
    .bind(cipher)
    .bind(now)
    .bind(now)
    .bind(&payload.to)
    .execute(pool)
    .await?;
    Ok(id)
}

/// 投递一批到期行(单遍;返回成功条数)。worker 以固定节奏调用。
/// 失败行:退避重排或置死信(投递失败不外抛 —— outbox 的错误面就是行状态)。
pub async fn deliver_due(
    pool: &SqlitePool,
    mailer: &dyn Mailer,
    master_key: &str,
    now: i64,
    limit: i64,
) -> AccountResult<usize> {
    let rows: Vec<(String, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT id, payload, attempts FROM mail_outbox \
         WHERE status = 'queued' AND next_attempt_at <= ? ORDER BY id LIMIT ?",
    )
    .bind(now)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let mut sent = 0usize;
    for (id, cipher, attempts) in rows {
        let plain = match crypto::open(master_key, &format!("{PAYLOAD_AAD_PREFIX}{id}"), &cipher) {
            Ok(p) => p,
            Err(_) => {
                mark_failed(pool, &id, "payload decryption failed", attempts, now).await?;
                continue;
            }
        };
        let payload: CodeMailPayload = match serde_json::from_str(&plain) {
            Ok(p) => p,
            Err(_) => {
                mark_failed(pool, &id, "payload corrupt", attempts, now).await?;
                continue;
            }
        };
        let Some(purpose) = CodePurpose::parse(&payload.purpose) else {
            mark_failed(pool, &id, "unknown purpose", attempts, now).await?;
            continue;
        };
        let Some(locale) = parse_locale(&payload.locale) else {
            mark_failed(pool, &id, "unknown locale", attempts, now).await?;
            continue;
        };
        match mailer
            .send_code(
                &payload.to,
                &payload.code,
                purpose,
                locale,
                &payload.brand,
                payload.ttl_secs,
                &payload.brand_color,
            )
            .await
        {
            Ok(from_addr) => {
                mark_sent(pool, &id, now, &from_addr).await?;
                sent += 1;
            }
            Err(e) => {
                mark_failed(pool, &id, &e.to_string(), attempts, now).await?;
            }
        }
    }
    Ok(sent)
}

/// 置送达(UNTRISEPTIUM_V1 令⑤:回填实际发件地址 —— `SentVia.from_addr`,
/// 投递记录「发件地址」列的事实源;空串 = 未知,呈现层走缺值占位)。
async fn mark_sent(pool: &SqlitePool, id: &str, now: i64, from_addr: &str) -> AccountResult<()> {
    sqlx::query("UPDATE mail_outbox SET status = 'sent', sent_at = ?, from_addr = ? WHERE id = ?")
        .bind(now)
        .bind(from_addr)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 失败处置:退避重排(仍在 `queued`,由 next_attempt_at 表达)或死信。
async fn mark_failed(
    pool: &SqlitePool,
    id: &str,
    error: &str,
    attempts: i64,
    now: i64,
) -> AccountResult<()> {
    let new_attempts = attempts + 1;
    let backoff = BASE_RETRY_SECS
        .saturating_mul(1i64 << (new_attempts - 1).min(12))
        .min(MAX_RETRY_SECS);
    let (status, next) = if new_attempts >= MAX_ATTEMPTS {
        (OutboxStatus::Dead.as_str(), now)
    } else {
        (OutboxStatus::Queued.as_str(), now.saturating_add(backoff))
    };
    sqlx::query(
        "UPDATE mail_outbox SET status = ?, attempts = ?, next_attempt_at = ?, \
         last_error = ? WHERE id = ?",
    )
    .bind(status)
    .bind(new_attempts)
    .bind(next)
    .bind(error)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// locale 反解(值域与 [`Locale::as_code`] 同源;未知语种 = 载荷损坏处置)。
fn parse_locale(code: &str) -> Option<Locale> {
    match code {
        "zh" => Some(Locale::Zh),
        "en" => Some(Locale::En),
        _ => None,
    }
}

/// 管理面快照行(TUNGSTEN D17 DoD 的「管理面可见」落地面)。
///
/// **零载荷字段** —— 密文不外泄、不解密(投递载荷含验证码明文,解密只在
/// worker 投递腿发生);`last_error` 是运维读得懂的死信因由,非用户数据。
/// UNTRISEPTIUM_V1 令⑤:+ `to_addr`/`from_addr` 明文运维元数据列(收件人
/// 入队时写、发件人投递成功腿写;旧行 NULL = 呈现层缺值占位)。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OutboxRow {
    pub id: String,
    pub status: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub next_attempt_at: i64,
    pub sent_at: Option<i64>,
    pub to_addr: Option<String>,
    pub from_addr: Option<String>,
}

/// 三态计数(`/metrics` gauge 与列表 total 的同一事实源)。
pub async fn counts(pool: &SqlitePool) -> AccountResult<Vec<(String, i64)>> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, COUNT(*) FROM mail_outbox GROUP BY status ORDER BY status")
            .fetch_all(pool)
            .await?;
    Ok(rows)
}

/// 三态闭集(`/metrics` gauge 的 label 值域与端点入参校验共用同一枚表;
/// 越集值由端点层挡掉 ⇒ 禁把用户串拼进 SQL)。
pub const STATUSES: [&str; 3] = ["queued", "sent", "dead"];

/// 只读分页(`created_at` 倒序 = 新问题先行;`status = None` = 全部三态)。
///
/// 排序键取 `created_at` 而非 `id`:入队 id 是 UUIDv7(常态下与时间同序),
/// 但**管理面的语义是「按发生时间倒排」** ⇒ 不依赖 id 形态的巧合(测试夹具
/// 刻意让 id 序与时间序相反,以钉住这条判据)。
///
/// 实现走 `hermes_core_data::run_paged`(AP16/V4 两段式分页单源);
/// 列清单**不含 payload** —— 载荷密文连读取面都不进(零解密由构造保证,
/// 而非靠端点自觉)。
pub async fn list_paged(
    pool: &SqlitePool,
    status: Option<&str>,
    limit: i64,
    offset: i64,
) -> AccountResult<(Vec<OutboxRow>, i64)> {
    let mut f = hermes_core_data::Filter::new();
    f.cond_if(
        status.is_some(),
        "status = ?",
        status.map(|s| hermes_core_data::Bind::Text(s.to_string())),
    );
    let page = hermes_core_data::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM mail_outbox{}", f.where_sql()),
            list_sql: &format!(
                "SELECT id, status, attempts, last_error, created_at, next_attempt_at, sent_at, \
                 to_addr, from_addr \
                 FROM mail_outbox{} ORDER BY created_at DESC, id DESC",
                f.where_sql()
            ),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

/// 清理终态行(装配层小时级维护与手动 purge 端点共用;保留窗内行不删)。
pub async fn purge_terminal(pool: &SqlitePool, now: i64, retain_secs: i64) -> AccountResult<u64> {
    let result = sqlx::query(
        "DELETE FROM mail_outbox \
         WHERE status IN ('sent','dead') AND created_at <= ?",
    )
    .bind(now.saturating_sub(retain_secs))
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct RecordingMailer {
        sent: Mutex<Vec<String>>,
        fail: std::sync::atomic::AtomicBool,
    }

    #[async_trait::async_trait]
    impl Mailer for RecordingMailer {
        async fn send_code(
            &self,
            to: &str,
            _code: &str,
            _purpose: CodePurpose,
            _locale: Locale,
            _brand: &str,
            _ttl_secs: i64,
            _brand_color: &str,
        ) -> AccountResult<String> {
            if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(AccountError::Mail("smtp down".into()));
            }
            self.sent.lock().unwrap().push(to.to_string());
            Ok(String::new())
        }
    }

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::SqlitePool::connect(&format!(
            "sqlite://{}/test.db?mode=rwc",
            dir.path().display()
        ))
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS mail_outbox (\
             id TEXT PRIMARY KEY, payload BLOB NOT NULL, \
             status TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','sent','dead')), \
             attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at INTEGER NOT NULL, \
             last_error TEXT, created_at INTEGER NOT NULL, sent_at INTEGER, \
             to_addr TEXT, from_addr TEXT)",
        )
        .execute(&pool)
        .await
        .unwrap();
        (pool, dir)
    }

    fn payload(to: &str) -> CodeMailPayload {
        CodeMailPayload {
            to: to.into(),
            code: "123456".into(),
            purpose: "register".into(),
            locale: "zh".into(),
            brand: "Acme".into(),
            ttl_secs: 600,
            // D4/V90:测试载荷 = 空串(出厂色),不参与这些用例的断言面
            brand_color: String::new(),
        }
    }

    #[tokio::test]
    async fn enqueue_deliver_retry_dead_lifecycle() {
        let (pool, _dir) = pool().await;
        let key = "ab".repeat(32);
        let mailer = RecordingMailer {
            sent: Mutex::new(vec![]),
            fail: std::sync::atomic::AtomicBool::new(true),
        };

        enqueue_code(&pool, &key, &payload("a@x"), 1_000)
            .await
            .unwrap();
        // 第一次投递失败 → 退避重排(仍 queued,60s 后)
        assert_eq!(
            deliver_due(&pool, &mailer, &key, 1_000, 10).await.unwrap(),
            0
        );
        let (status, attempts, next): (String, i64, i64) =
            sqlx::query_as("SELECT status, attempts, next_attempt_at FROM mail_outbox")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((status.as_str(), attempts), ("queued", 1));
        assert_eq!(next, 1_060);

        // 退避窗内不投
        assert_eq!(
            deliver_due(&pool, &mailer, &key, 1_100, 10).await.unwrap(),
            0
        );
        // 修好上游 → 按实际到期时刻投递成功
        mailer
            .fail
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let due: i64 = sqlx::query_scalar("SELECT next_attempt_at FROM mail_outbox")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(deliver_due(&pool, &mailer, &key, due, 10).await.unwrap(), 1);
        let (status, sent_at): (String, Option<i64>) =
            sqlx::query_as("SELECT status, sent_at FROM mail_outbox")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "sent");
        assert_eq!(sent_at, Some(due));
        assert_eq!(mailer.sent.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn dead_after_max_attempts_and_purge_terminal() {
        let (pool, _dir) = pool().await;
        let key = "ab".repeat(32);
        let mailer = RecordingMailer {
            sent: Mutex::new(vec![]),
            fail: std::sync::atomic::AtomicBool::new(true),
        };
        enqueue_code(&pool, &key, &payload("b@x"), 1_000)
            .await
            .unwrap();
        // 5 轮投递全失败(逐轮把时钟推过退避窗)→ dead
        let mut now = 1_000i64;
        for _ in 0..5 {
            deliver_due(&pool, &mailer, &key, now, 10).await.unwrap();
            let next: i64 = sqlx::query_scalar("SELECT next_attempt_at FROM mail_outbox")
                .fetch_one(&pool)
                .await
                .unwrap();
            now = next;
        }
        let (status, attempts): (String, i64) =
            sqlx::query_as("SELECT status, attempts FROM mail_outbox")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((status.as_str(), attempts), ("dead", 5));
        assert!(mailer.sent.lock().unwrap().is_empty());
        // 终态行可清理
        assert_eq!(
            purge_terminal(
                &pool,
                now + 7 * hermes_core_primitives::time::DAY_SECS,
                7 * hermes_core_primitives::time::DAY_SECS
            )
            .await
            .unwrap(),
            1
        );
    }
}
