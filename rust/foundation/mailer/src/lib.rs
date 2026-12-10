//! hermes-router-mailer — 通用 SMTP 发送组件(PORTAL_V3 D1)。
//!
//! 与业务**完全隔离**的纯传输层:多账号发送池(round-robin 负载均衡 +
//! 失败顺延 failover)、MIME 构造、管理台测试信工具。零业务知识:
//! * 不依赖 sqlx/axum/任何业务 crate(foundation 层纯净,BP §3.2);
//! * 不含模板与文案(业务邮件由调用方渲染好 HTML/text 传入);
//! * 不落日志的内容 = 密码/完整收件人(端口纪律,沿用 account::Mailer 先例)。
//!
//! 依赖仅 lettre 0.11(Rust 事实标准 SMTP 库)——禁止手搓协议自研(PORTAL_V3 ⑫)。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::RwLock;

/// 出站 TLS 形态(缺省 starttls,与既有 SMTP 语义一致)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderTls {
    None,
    StartTls,
    Tls,
}

impl SenderTls {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "none" => Some(Self::None),
            "tls" => Some(Self::Tls),
            "starttls" => Some(Self::StartTls),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::StartTls => "starttls",
            Self::Tls => "tls",
        }
    }
}

/// 一条发件账号(管理端配置经解密后传入;本组件不接触密文)。
///
/// TUNGSTEN_V1 D2(阶段一):`password` 为内存中的 SMTP 凭据明文,
/// `ZeroizeOnDrop` 保证快照丢弃(热重建/发送结束)时零化,不留悬空副本。
#[derive(Debug, Clone, zeroize::Zeroize, zeroize::ZeroizeOnDrop)]
pub struct SenderAccount {
    pub label: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    /// 发件人地址(信封 From;iCloud 等服务商要求 = 认证账号)
    pub from: String,
    /// 非敏感枚举(Copy),不参与零化
    #[zeroize(skip)]
    pub tls: SenderTls,
}

/// 出站邮件(业务侧已渲染完成;html+text 双部分)。
#[derive(Debug, Clone)]
pub struct OutgoingMail {
    pub to: String,
    pub subject: String,
    pub html: String,
    pub text: String,
}

/// 发送成功结果:实际使用的账号标签(负载均衡证据/排障) +
/// 发件人地址(UNTRISEPTIUM_V1 令⑤:投递记录「发件地址」列的事实源)。
#[derive(Debug, Clone)]
pub struct SentVia {
    pub sender_label: String,
    pub from_addr: String,
}

#[derive(Debug, thiserror::Error)]
pub enum MailError {
    /// 收件人/发件人地址非法或 MIME 构造失败(不触网)
    #[error("invalid mail: {0}")]
    Invalid(String),
    /// 池中无启用账号(视同未配置,呈现层映射 503 email_not_configured)
    #[error("no mail sender configured")]
    NotConfigured,
    /// 全部账号发送失败(回传末错摘要;单账号不内部重试,重试语义交给调用方)
    #[error("all senders failed; last error: {0}")]
    AllSendersFailed(String),
    /// 单账号投递失败(TUNGSTEN_V1 D16:旧形态把单账号 SMTP 失败也归入
    /// AllSendersFailed —— 语义误用;池级失败由 `SenderPool::send` 聚合回传)
    #[error("mail send failed: {0}")]
    SendFailed(String),
}

/// 多账号发送池:发信起始索引 round-robin,失败顺延下一账号(全失败回传末错)。
/// `rebuild` 热重建(管理端写路径后调用),进行中的发送用旧快照完成。
pub struct SenderPool {
    accounts: RwLock<Arc<Vec<SenderAccount>>>,
    cursor: AtomicUsize,
}

impl Default for SenderPool {
    fn default() -> Self {
        Self::empty()
    }
}

impl SenderPool {
    pub fn empty() -> Self {
        Self {
            accounts: RwLock::new(Arc::new(Vec::new())),
            cursor: AtomicUsize::new(0),
        }
    }

    /// 以启用账号表热重建(调用方负责过滤 is_enabled)。
    pub async fn rebuild(&self, accounts: Vec<SenderAccount>) {
        *self.accounts.write().await = Arc::new(accounts);
    }

    pub async fn is_empty(&self) -> bool {
        self.accounts.read().await.is_empty()
    }

    /// 发送一封邮件:round-robin 选起始账号,失败顺延;全失败回传末错。
    pub async fn send(&self, mail: OutgoingMail) -> Result<SentVia, MailError> {
        let accounts = self.accounts.read().await.clone();
        if accounts.is_empty() {
            return Err(MailError::NotConfigured);
        }
        let n = accounts.len();
        let start = self.cursor.fetch_add(1, Ordering::Relaxed) % n;
        let mut last_err = String::new();
        for offset in 0..n {
            let account = &accounts[(start + offset) % n];
            match deliver(account, &mail).await {
                Ok(()) => {
                    // 负载均衡观测点:标签为管理端自定义名,不含收件人/凭据(C-6 同源)
                    tracing::info!(sender = %account.label, "mail sent via sender pool");
                    return Ok(SentVia {
                        sender_label: account.label.clone(),
                        from_addr: account.from.clone(),
                    });
                }
                Err(e) => {
                    tracing::warn!(
                        sender = %account.label,
                        error = %e,
                        "mail sender failed; failing over to next account"
                    );
                    last_err = e.to_string();
                }
            }
        }
        Err(MailError::AllSendersFailed(last_err))
    }
}

/// 管理台测试信(通用工具,非业务文案)。PINNACLE_V1 D1(业主要求①):
/// 品牌参数化 —— 收件人可见面禁具名字面量,品牌单源由调用点(管理台读库)注入。
pub fn test_mail(to: &str, brand: &str) -> OutgoingMail {
    OutgoingMail {
        to: to.to_string(),
        subject: format!("{brand} 发件测试 / {brand} test mail"),
        html: format!(
            "<p>这是一封来自 {brand} 的测试邮件。</p>\
             <p>This is a test mail from {brand} at {now}.</p>",
            now = chrono_now()
        ),
        text: format!(
            "这是一封来自 {brand} 的测试邮件。\n\
             This is a test mail from {brand} at {now}.\n",
            now = chrono_now()
        ),
    }
}

fn chrono_now() -> String {
    // TG05/D1:取时钟恒走全程序唯一取时钟点(RFC3339 非必要,测试信可读即可)
    format!("unix:{}", hermes_core_primitives::time::now_epoch())
}

/// 单账号投递(lettre;构信失败不触网)。单账号不重试——重试语义交给调用方/用户重发。
async fn deliver(account: &SenderAccount, mail: &OutgoingMail) -> Result<(), MailError> {
    use lettre::message::MultiPart;
    use lettre::transport::smtp::authentication::Credentials;
    use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

    let from = account
        .from
        .parse()
        .map_err(|e| MailError::Invalid(format!("invalid from address: {e}")))?;
    let to = mail
        .to
        .parse()
        .map_err(|e| MailError::Invalid(format!("invalid recipient: {e}")))?;

    let email = Message::builder()
        .from(from)
        .to(to)
        .subject(&mail.subject)
        .multipart(MultiPart::alternative_plain_html(
            mail.text.clone(),
            mail.html.clone(),
        ))
        .map_err(|e| MailError::Invalid(format!("build mime: {e}")))?;

    let builder = match account.tls {
        SenderTls::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&account.host)
            .port(account.port),
        SenderTls::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&account.host)
            .map_err(|e| MailError::Invalid(format!("smtp relay: {e}")))?
            .port(account.port.max(465)),
        // 缺省 STARTTLS(587)
        SenderTls::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&account.host)
            .map_err(|e| MailError::Invalid(format!("smtp starttls: {e}")))?
            .port(if account.port == 0 { 587 } else { account.port }),
    };
    let transport = if account.username.is_empty() {
        builder.build()
    } else {
        builder
            .credentials(Credentials::new(
                account.username.clone(),
                account.password.clone(),
            ))
            .build()
    };
    transport
        .send(email)
        .await
        .map_err(|e| MailError::SendFailed(format!("smtp send: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(label: &str) -> SenderAccount {
        SenderAccount {
            label: label.to_string(),
            host: "127.0.0.1".to_string(),
            port: 1, // 不触网:非法收件人先在构信阶段失败
            username: "u".to_string(),
            password: "p".to_string(),
            from: "noreply@test.local".to_string(),
            tls: SenderTls::None,
        }
    }

    fn mail() -> OutgoingMail {
        OutgoingMail {
            to: "to@test.local".to_string(),
            subject: "s".to_string(),
            html: "<p>h</p>".to_string(),
            text: "t".to_string(),
        }
    }

    #[tokio::test]
    async fn empty_pool_reports_not_configured() {
        let pool = SenderPool::empty();
        assert!(pool.is_empty().await);
        assert!(matches!(
            pool.send(mail()).await,
            Err(MailError::NotConfigured)
        ));
    }

    #[tokio::test]
    async fn rebuild_replaces_accounts_and_is_empty_reflects() {
        let pool = SenderPool::empty();
        pool.rebuild(vec![account("a")]).await;
        assert!(!pool.is_empty().await);
        pool.rebuild(vec![]).await;
        assert!(pool.is_empty().await);
    }

    #[tokio::test]
    async fn all_fail_reports_last_error_not_configured() {
        let pool = SenderPool::empty();
        pool.rebuild(vec![account("a"), account("b")]).await;
        // 端口 1 连接必败 → 全失败回传末错(非 NotConfigured)
        match pool.send(mail()).await {
            Err(MailError::AllSendersFailed(_)) => {}
            other => panic!("expected AllSendersFailed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn test_mail_builds_valid_fields() {
        let m = test_mail("x@y.local", "Acme Portal");
        assert_eq!(m.to, "x@y.local");
        assert!(!m.subject.is_empty() && !m.html.is_empty() && !m.text.is_empty());
        // PINNACLE_V1 D1:品牌参数化(具名字面量禁回归)
        assert!(m.subject.starts_with("Acme Portal") && m.html.contains("Acme Portal"));
        assert!(!m.subject.contains("Hermes Router") && !m.html.contains("Hermes Router"));
    }

    #[test]
    fn tls_parse_roundtrip() {
        assert_eq!(SenderTls::parse("none"), Some(SenderTls::None));
        assert_eq!(SenderTls::parse("starttls"), Some(SenderTls::StartTls));
        assert_eq!(SenderTls::parse("tls"), Some(SenderTls::Tls));
        assert_eq!(SenderTls::parse("other"), None);
        assert_eq!(SenderTls::StartTls.as_str(), "starttls");
    }

    #[test]
    fn invalid_recipient_fails_without_network() {
        // 构信阶段即失败(同步错误),证明 deliver 不触网即可判非法地址
        let acc = account("a");
        let bad = OutgoingMail {
            to: "not-an-email".to_string(),
            subject: "s".to_string(),
            html: "h".to_string(),
            text: "t".to_string(),
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt.block_on(deliver(&acc, &bad)).unwrap_err();
        assert!(matches!(err, MailError::Invalid(_)));
    }
}
