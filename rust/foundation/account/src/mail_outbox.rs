//! 邮件投递记录（请求内发送，无队列/worker/后台重试）。
//!
//! * 业务写路径在响应前同步发送验证码，最多三次立即尝试，仍失败记 `dead`；
//! * 每次尝试结果落一条不可变记录（admin `/mail-outbox` 可查）；
//! * 载荷以主密钥 AES-256-GCM 密文落库，验证码明文不进入 DB 读取面；
//! * 组合（渲染）仍由 `Mailer::send_code` 承担，时间参数由调用方传入。

use hermes_core_primitives::crypto;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::mailer::{Locale, Mailer};
use crate::verification::CodePurpose;
// 错误类型仅在下方测试替身里构造(生产腿经 `AccountResult` 上抛)⇒ 按 cfg 引入,
// 免得为非生产代码留一条常开的 `use`。
use crate::{AccountError, AccountResult};

/// AAD 域前缀(域单源;TG06/D6:主密钥轮换域注册制引用此常量 —— 禁两处手搓)。
pub const PAYLOAD_AAD_PREFIX: &str = "hermes-router:mailoutbox:";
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

/// 请求内直接发送并记录结果：无队列、无重试、无 worker。
/// 成功/失败都只落一条不可变投递记录，失败由用户重新请求。
pub async fn send_code_now(
    pool: &SqlitePool,
    mailer: &dyn Mailer,
    master_key: &str,
    payload: &CodeMailPayload,
    now: i64,
) -> AccountResult<String> {
    let plain = serde_json::to_string(payload)
        .map_err(|_| sqlx::Error::Protocol("mail payload serialize failed".into()))?;
    let id = uuid::Uuid::now_v7().simple().to_string();
    let cipher = crypto::seal(
        master_key,
        &format!("{PAYLOAD_AAD_PREFIX}{id}"),
        plain.as_bytes(),
    )
    .map_err(|_| sqlx::Error::Protocol("mail payload seal failed".into()))?;
    let Some(purpose) = CodePurpose::parse(&payload.purpose) else {
        return Err(AccountError::Mail("unknown mail purpose".into()));
    };
    let Some(locale) = parse_locale(&payload.locale) else {
        return Err(AccountError::Mail("unknown mail locale".into()));
    };
    // 请求内有限重试（无队列/worker）：最多三次立即尝试，仍失败即记 dead。
    let mut attempts = 0i64;
    let result = loop {
        attempts += 1;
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
            Ok(from) => break Ok(from),
            Err(error) if attempts < 3 => {
                tracing::debug!(attempt = attempts, %error, "mail send attempt failed; retrying");
            }
            Err(error) => break Err(error),
        }
    };
    let (status, sent_at, from_addr, last_error) = match result {
        Ok(from) => ("sent", Some(now), Some(from), None),
        Err(e) => ("dead", None, None, Some(e.to_string())),
    };
    sqlx::query(
        "INSERT INTO mail_outbox \
         (id, payload, status, attempts, next_attempt_at, created_at, sent_at, to_addr, from_addr, last_error) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(cipher)
    .bind(status)
    .bind(attempts)
    .bind(now)
    .bind(now)
    .bind(sent_at)
    .bind(&payload.to)
    .bind(from_addr)
    .bind(last_error)
    .execute(pool)
    .await?;
    if status == "dead" {
        return Err(AccountError::Mail("mail send failed".into()));
    }
    Ok(id)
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
/// 实现走 `hermes_router_db::run_paged`(AP16/V4 两段式分页单源);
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
    let page = hermes_router_db::run_paged(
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
    use std::sync::atomic::{AtomicBool, Ordering};

    struct RecordingMailer {
        fail: AtomicBool,
    }

    #[async_trait::async_trait]
    impl Mailer for RecordingMailer {
        async fn send_code(
            &self,
            _to: &str,
            _code: &str,
            _purpose: CodePurpose,
            _locale: Locale,
            _brand: &str,
            _ttl_secs: i64,
            _brand_color: &str,
        ) -> AccountResult<String> {
            if self.fail.load(Ordering::SeqCst) {
                Err(AccountError::Mail("test fail".into()))
            } else {
                Ok("no-reply@example.com".into())
            }
        }
    }

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = SqlitePool::connect(&format!(
            "sqlite://{}?mode=rwc",
            dir.path().join("mail.db").display()
        ))
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE mail_outbox (id TEXT PRIMARY KEY, payload BLOB NOT NULL,              status TEXT NOT NULL CHECK (status IN ('queued','sent','dead')),              attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at INTEGER NOT NULL,              last_error TEXT, created_at INTEGER NOT NULL, sent_at INTEGER,              to_addr TEXT, from_addr TEXT)",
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
            brand_color: String::new(),
        }
    }

    #[tokio::test]
    async fn send_records_result_with_bounded_inline_retry() {
        let (pool, _dir) = pool().await;
        let key = "ab".repeat(32);
        let mailer = RecordingMailer {
            fail: AtomicBool::new(true),
        };
        assert!(send_code_now(&pool, &mailer, &key, &payload("a@x"), 1_000)
            .await
            .is_err());
        let (status, attempts): (String, i64) =
            sqlx::query_as("SELECT status, attempts FROM mail_outbox")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((status.as_str(), attempts), ("dead", 3));
        mailer.fail.store(false, Ordering::SeqCst);
        send_code_now(&pool, &mailer, &key, &payload("b@x"), 1_001)
            .await
            .unwrap();
        let sent: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mail_outbox WHERE status='sent'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(sent, 1);
        let (rows, total) = list_paged(&pool, Some("sent"), 10, 0).await.unwrap();
        assert_eq!(total, 1);
        assert_eq!(rows[0].to_addr.as_deref(), Some("b@x"));
        assert_eq!(rows[0].from_addr.as_deref(), Some("no-reply@example.com"));
        assert!(rows[0].sent_at.is_some());
    }
}
