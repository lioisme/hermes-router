//! `hermes-router-invite` —— 邀请域(RUTHENIUM_V1 D10;平台套件成员)。
//!
//! 领域资产:邀请码([`InviteCodeRow`],Crockford 100-bit 归一码)、邀请关系
//! ([`InviteRelationRow`],一人一邀请人)、消费引擎([`consume`],单事务
//! 条件更新守卫族)、个人码惰性铸造([`ensure_personal_code`],幂等)。
//!
//! 边界(不变量 V95/V96):
//! * **零业务符号**:不感知钱包/订阅/计划/模型 —— 奖励是消费方域的事
//!   (业务 → 邀请域单向读取关系;禁反向,V95);
//! * **零 users 表 SQL**(接缝 J-1 同缝):`user_id` 为不透明字符串,
//!   存在性由调用方(装配层/呈现 handler)保证;
//! * 依赖白名单 = `shared` + `data`;
//! * 时间 = epoch 整数秒(V2);码生成/归一 = `shared::crockford` 单源。
//!
//! schema:全仓唯一基线 = `rust/db/schema_baseline.sql`(UNQUADBIUM 令③压扁,零迁移)。

use serde::Serialize;
use sqlx::FromRow;

// ─── 行模型 ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct InviteCodeRow {
    pub id: i64,
    pub code: String,
    pub label: String,
    pub inviter_user_id: Option<String>,
    pub max_uses: i64,
    pub used_count: i64,
    pub expires_at: Option<i64>,
    pub is_enabled: i64,
    pub created_at: i64,
}

impl InviteCodeRow {
    pub fn is_enabled(&self) -> bool {
        self.is_enabled != 0
    }
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct InviteRelationRow {
    pub id: i64,
    pub code_id: Option<i64>,
    pub inviter_user_id: Option<String>,
    pub invitee_user_id: String,
    pub created_at: i64,
}

// ─── 消费守卫族(V96;每枚事实一个稳定码,禁合并呈现)────────────────────────

#[derive(Debug)]
pub enum InviteError {
    /// 码不存在(含归一后长度不符)
    Invalid,
    Disabled,
    Expired,
    Exhausted,
    /// 该用户已存在邀请关系(一人一邀请人)
    AlreadyUsed,
    /// 个人码不得自用
    SelfInvite,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for InviteError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

impl InviteError {
    /// 稳定码(呈现层 → i18n;V11 错误归域)。
    pub fn code(self) -> &'static str {
        match self {
            Self::Invalid => "invite_invalid",
            Self::Disabled => "invite_disabled",
            Self::Expired => "invite_expired",
            Self::Exhausted => "invite_exhausted",
            Self::AlreadyUsed => "invite_already_used",
            Self::SelfInvite => "invite_self",
            Self::Db(_) => "invite_invalid",
        }
    }
}

// ─── 查询 ───────────────────────────────────────────────────────────────────

/// 个人码哨位(管理端列表据此排除 —— 个人码只经 `/v1/invites` 本人面出现)。
pub const PERSONAL_LABEL: &str = "__personal__";

const CODE_COLS: &str =
    "id, code, label, inviter_user_id, max_uses, used_count, expires_at, is_enabled, created_at";

/// VANADIUM_V1 D4(V114):唯一可见形态 = **带邀请人的个人码**。
/// `inviter_user_id IS NOT NULL` 写进查询本身,而非各调用点补判断 ——
/// 退役系统码若只删端点,存量行仍可经此命中并放行 = 「界面没了、后门还在」。
pub async fn find_by_code(
    exec: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    normalized_code: &str,
) -> Result<Option<InviteCodeRow>, sqlx::Error> {
    let sql = format!(
        "SELECT {CODE_COLS} FROM invite_codes WHERE code = ? AND inviter_user_id IS NOT NULL"
    );
    sqlx::query_as(&sql)
        .bind(normalized_code)
        .fetch_optional(exec)
        .await
}

pub async fn relation_for_invitee(
    exec: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    invitee_user_id: &str,
) -> Result<Option<InviteRelationRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, code_id, inviter_user_id, invitee_user_id, created_at \
         FROM invite_relations WHERE invitee_user_id = ?",
    )
    .bind(invitee_user_id)
    .fetch_optional(exec)
    .await
}

/// 邀请者的受邀名单(时间倒序;用户名解析由呈现层完成 —— 本域零 users SQL)。
pub async fn relations_of_inviter(
    pool: &sqlx::SqlitePool,
    inviter_user_id: &str,
) -> Result<Vec<InviteRelationRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, code_id, inviter_user_id, invitee_user_id, created_at \
         FROM invite_relations WHERE inviter_user_id = ? ORDER BY id DESC",
    )
    .bind(inviter_user_id)
    .fetch_all(pool)
    .await
}

/// 受邀人**全部**绑定指定平台的人数（`providers` 为空 = 全部受邀人）。
///
/// UNHEXHEXIUM_V1 W1(令⑦):营销证据查询住邀请域；宿主零直读 `invite_relations`。
/// 语义 = 每个受邀人须绑定全部所选平台（与业主「多选 = 全部满足」裁决同律）。
pub async fn count_invitees_with_all(
    pool: &sqlx::SqlitePool,
    inviter_user_id: &str,
    providers: &[String],
) -> Result<i64, sqlx::Error> {
    if providers.is_empty() {
        return sqlx::query_scalar(
            "SELECT COUNT(*) FROM invite_relations WHERE inviter_user_id = ?",
        )
        .bind(inviter_user_id)
        .fetch_one(pool)
        .await;
    }
    let mut sql = String::from(
        "SELECT COUNT(*) FROM invite_relations r WHERE r.inviter_user_id = ? \
         AND (SELECT COUNT(DISTINCT o.provider) FROM user_oauth_identities o \
              WHERE o.user_id = r.invitee_user_id AND o.provider IN (",
    );
    for i in 0..providers.len() {
        if i > 0 {
            sql.push(',');
        }
        sql.push('?');
    }
    sql.push_str(")) = ?");
    let mut q = sqlx::query_scalar::<_, i64>(&sql).bind(inviter_user_id);
    for p in providers {
        q = q.bind(p);
    }
    q.bind(providers.len() as i64).fetch_one(pool).await
}

// ─── 铸造与治理 ─────────────────────────────────────────────────────────────

/// 码符号数(15D D14:新铸邀请码缺省 5 位 = 25 bit Crockford 熵;旧码兼容)。
pub const INVITE_CODE_LEN: usize = 5;
/// 存量 20 位码兼容长度(消费端双长度接受;新码不再铸 20 位)。
pub const INVITE_CODE_LEN_LEGACY: usize = 20;

/// 管理端只读台账(V114:码面退役,治理面只剩关系)。倒序 = 新关系在前。
pub async fn list_relations_paged(
    pool: &sqlx::SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<InviteRelationRow>, i64), sqlx::Error> {
    let rows: Vec<InviteRelationRow> = sqlx::query_as(
        "SELECT id, code_id, inviter_user_id, invitee_user_id, created_at \
         FROM invite_relations ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    let total: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM invite_relations")
        .fetch_one(pool)
        .await?;
    Ok((rows, total.0))
}

/// 个人码惰性铸造(幂等:一人恰一枚,首访问 /v1/invites 时铸造)。V96。
pub async fn ensure_personal_code(
    exec: &mut sqlx::SqliteConnection,
    user_id: &str,
    now: i64,
) -> Result<InviteCodeRow, InviteError> {
    if let Some(existing) =
        sqlx::query_as::<_, InviteCodeRow>(&format!(
            "SELECT {CODE_COLS} FROM invite_codes WHERE inviter_user_id = ? AND label = ? ORDER BY id LIMIT 1",
        ))
        .bind(user_id)
        .bind(PERSONAL_LABEL)
        .fetch_optional(&mut *exec)
        .await?
    {
        return Ok(existing);
    }
    // 15D D14:5 位码空间小,唯一冲突重试(最多 3 次;再失败上抛真实 DB 错)。
    let mut code = hermes_core_primitives::crockford::generate(INVITE_CODE_LEN);
    let mut inserted = None;
    for _attempt in 0..3 {
        match sqlx::query_scalar::<_, i64>(
            "INSERT INTO invite_codes (code, label, inviter_user_id, max_uses, created_at) \
                 VALUES (?, ?, ?, 0, ?) RETURNING id",
        )
        .bind(&code)
        .bind(PERSONAL_LABEL)
        .bind(user_id)
        .bind(now)
        .fetch_one(&mut *exec)
        .await
        {
            Ok(id) => {
                inserted = Some((code.clone(), id));
                break;
            }
            Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
                code = hermes_core_primitives::crockford::generate(INVITE_CODE_LEN);
                continue;
            }
            Err(e) => return Err(e.into()),
        }
    }
    let (code, id) = inserted.expect("3 次唯一冲突重试后仍失败 = 空间/并发异常");
    Ok(InviteCodeRow {
        id,
        code,
        label: PERSONAL_LABEL.into(),
        inviter_user_id: Some(user_id.into()),
        max_uses: 0,
        used_count: 0,
        expires_at: None,
        is_enabled: 1,
        created_at: now,
    })
}

// ─── 消费引擎(V96:单事务条件更新 + 守卫族)────────────────────────────────

/// 消费一枚邀请码并落邀请关系。`exec` 必须是**事务内**执行器(注册腿把
/// 「预检 → 建户 → 消费」包进同一事务,任一步失败整体回滚 = 零残留)。
///
/// 守卫序(逐枚独立稳定码):Invalid → Disabled → Expired → SelfInvite →
/// AlreadyUsed → Exhausted;容量守卫 = 条件 UPDATE(`used_count < max_uses
/// ∨ max_uses = 0`),并发双花由 UPDATE 行级原子性兜底。
pub async fn consume(
    exec: &mut sqlx::SqliteConnection,
    raw_code: &str,
    invitee_user_id: &str,
    now: i64,
) -> Result<InviteRelationRow, InviteError> {
    let normalized = hermes_core_primitives::crockford::normalize(raw_code);
    if normalized.len() != INVITE_CODE_LEN && normalized.len() != INVITE_CODE_LEN_LEGACY {
        return Err(InviteError::Invalid);
    }
    let Some(code) = find_by_code(&mut *exec, &normalized).await? else {
        return Err(InviteError::Invalid);
    };
    if !code.is_enabled() {
        return Err(InviteError::Disabled);
    }
    if let Some(expires_at) = code.expires_at {
        if now >= expires_at {
            return Err(InviteError::Expired);
        }
    }
    if code.inviter_user_id.as_deref() == Some(invitee_user_id) {
        return Err(InviteError::SelfInvite);
    }
    if relation_for_invitee(&mut *exec, invitee_user_id)
        .await?
        .is_some()
    {
        return Err(InviteError::AlreadyUsed);
    }
    // 条件更新守卫:并发双花在此被行级原子性挡下(0 行受影响 = 名额已尽)
    let updated = sqlx::query(
        "UPDATE invite_codes SET used_count = used_count + 1 \
         WHERE id = ? AND is_enabled = 1 AND (max_uses = 0 OR used_count < max_uses) \
         AND (expires_at IS NULL OR expires_at > ?)",
    )
    .bind(code.id)
    .bind(now)
    .execute(&mut *exec)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(InviteError::Exhausted);
    }
    let relation = sqlx::query_as(
        "INSERT INTO invite_relations (code_id, inviter_user_id, invitee_user_id, created_at) \
         VALUES (?, ?, ?, ?) \
         RETURNING id, code_id, inviter_user_id, invitee_user_id, created_at",
    )
    .bind(code.id)
    .bind(code.inviter_user_id.clone())
    .bind(invitee_user_id)
    .bind(now)
    .fetch_one(&mut *exec)
    .await?;
    Ok(relation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection as _;

    async fn pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("{}/test.db", dir.path().display());
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&url)
            .create_if_missing(true);
        // 本域自足:invite 段零跨域 FK,夹具不引身份链(V95 依赖白名单可臂级机检)
        // UNQUADBIUM 令③:基线在**专用一次性连接**上应用(连接级 FK pragma 不污染
        // 池连接;池连接保持 sqlx 缺省 foreign_keys=on,SET NULL 语义由真 FK 承载)。
        {
            let mut conn = sqlx::SqliteConnection::connect_with(&options)
                .await
                .unwrap();
            sqlx::raw_sql(include_str!("../../../db/schema_baseline.sql"))
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::raw_sql("PRAGMA user_version = 1;")
                .execute(&mut conn)
                .await
                .unwrap();
            conn.close().await.unwrap();
        }
        let pool = sqlx::SqlitePool::connect_with(options).await.unwrap();
        (pool, dir)
    }

    async fn personal(pool: &sqlx::SqlitePool, user: &str, now: i64) -> InviteCodeRow {
        let mut tx = pool.begin().await.unwrap();
        let row = ensure_personal_code(&mut tx, user, now).await.unwrap();
        tx.commit().await.unwrap();
        row
    }

    /// 铸一枚**带邀请人**的码并设定名额/有效期(测试专用;生产唯一入口 = 个人码惰性铸造)。
    async fn seed_code(
        pool: &sqlx::SqlitePool,
        inviter: Option<&str>,
        max_uses: i64,
        expires_at: Option<i64>,
        now: i64,
    ) -> (i64, String) {
        let code = hermes_core_primitives::crockford::generate(INVITE_CODE_LEN);
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO invite_codes (code, label, inviter_user_id, max_uses, expires_at, created_at) \
             VALUES (?, '', ?, ?, ?, ?) RETURNING id",
        )
        .bind(&code)
        .bind(inviter)
        .bind(max_uses)
        .bind(expires_at)
        .bind(now)
        .fetch_one(pool)
        .await
        .unwrap();
        (id, code)
    }

    /// TERBIUM_V1 D7(第六十三次业主令⑧「邀请码太长了,要求默认是五个字符」):
    /// 新生成邀请码**恒 5 字符**契约 —— 常量 = 5,生成路径长度断言;
    /// legacy 20 位仅存量消费兼容(`consume` 双长度校验),不再生成。
    #[test]
    fn generated_invite_code_is_five_chars() {
        assert_eq!(INVITE_CODE_LEN, 5, "邀请码默认长度必须 = 5(防回潮 20 位)");
        for _ in 0..8 {
            let code = hermes_core_primitives::crockford::generate(INVITE_CODE_LEN);
            assert_eq!(code.len(), 5, "新生成邀请码必须 5 字符");
            assert!(code
                .chars()
                .all(|c| hermes_core_primitives::crockford::ALPHABET.contains(&(c as u8))));
        }
    }

    /// V114 主 case:个人码可被他人消费;一人一邀请人由 UNIQUE 兜住。
    #[tokio::test]
    async fn personal_code_applies_once_per_invitee() {
        let (pool, _dir) = pool().await;
        let p = personal(&pool, "inviter-1", 100).await;
        assert_eq!(p.inviter_user_id.as_deref(), Some("inviter-1"));

        let mut tx = pool.begin().await.unwrap();
        let rel = consume(&mut tx, &p.code, "user-b", 200).await.unwrap();
        assert_eq!(rel.inviter_user_id.as_deref(), Some("inviter-1"));
        assert_eq!(rel.code_id, Some(p.id));
        tx.commit().await.unwrap();

        // 同一被邀请人再消费(哪怕个人码名额无限)→ AlreadyUsed
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            consume(&mut tx, &p.code, "user-b", 210)
                .await
                .unwrap_err()
                .code(),
            "invite_already_used"
        );
        tx.commit().await.unwrap();
        // 幂等:二次访问本人面不产生第二枚个人码
        let again = personal(&pool, "inviter-1", 300).await;
        assert_eq!(again.id, p.id, "个人码惰性铸造必须幂等(V96)");
    }

    /// V114 反证:无邀请人的码(旧「系统码」形态)结构性不可消费。
    /// 只删管理端点而不动这条谓词 = 「界面没了、后门还在」,本用例即该缺口的钉。
    #[tokio::test]
    async fn code_without_inviter_is_invisible_to_the_engine() {
        let (pool, _dir) = pool().await;
        let (_id, code) = seed_code(&pool, None, 0, None, 100).await;
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            consume(&mut tx, &code, "user-x", 200)
                .await
                .unwrap_err()
                .code(),
            "invite_invalid",
            "inviter IS NULL 的码不得被消费引擎看见"
        );
        tx.commit().await.unwrap();
    }

    /// 守卫族逐枚独立稳定码,禁合并呈现(V96)。
    #[tokio::test]
    async fn guards_are_enumerated_not_merged() {
        let (pool, _dir) = pool().await;
        // ① Invalid:归一后长度不符
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            consume(&mut tx, "SHORT", "u", 100)
                .await
                .unwrap_err()
                .code(),
            "invite_invalid"
        );
        tx.commit().await.unwrap();
        // ② Disabled
        let (_id, code) = seed_code(&pool, Some("inv"), 0, None, 100).await;
        sqlx::query("UPDATE invite_codes SET is_enabled = 0 WHERE id = ?")
            .bind(_id)
            .execute(&pool)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            consume(&mut tx, &code, "u2", 100).await.unwrap_err().code(),
            "invite_disabled"
        );
        tx.commit().await.unwrap();
        // ③ Expired
        let (_id2, code2) = seed_code(&pool, Some("inv"), 0, Some(150), 100).await;
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            consume(&mut tx, &code2, "u3", 200)
                .await
                .unwrap_err()
                .code(),
            "invite_expired"
        );
        tx.commit().await.unwrap();
        // ④ Exhausted(名额位仍属数据契约,只是生产侧不再铸造带名额的码)
        let (_id3, code3) = seed_code(&pool, Some("inv"), 1, None, 100).await;
        let mut tx = pool.begin().await.unwrap();
        consume(&mut tx, &code3, "u4", 100).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            consume(&mut tx, &code3, "u5", 100)
                .await
                .unwrap_err()
                .code(),
            "invite_exhausted"
        );
        tx.commit().await.unwrap();
        // ⑤ SelfInvite:个人码自用
        let p = personal(&pool, "inviter-9", 100).await;
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            consume(&mut tx, &p.code, "inviter-9", 100)
                .await
                .unwrap_err()
                .code(),
            "invite_self"
        );
        tx.commit().await.unwrap();
    }

    /// 删码不丢关系(V96:code_id SET NULL + inviter 快照列)。
    #[tokio::test]
    async fn relation_survives_code_deletion() {
        let (pool, _dir) = pool().await;
        let (id, code) = seed_code(&pool, Some("inv"), 0, None, 100).await;
        let mut tx = pool.begin().await.unwrap();
        consume(&mut tx, &code, "u5", 100).await.unwrap();
        tx.commit().await.unwrap();
        sqlx::query("DELETE FROM invite_codes WHERE id = ?")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        let kept = relation_for_invitee(&pool, "u5").await.unwrap().unwrap();
        assert_eq!(kept.code_id, None, "码行删除后关系存续");
        assert_eq!(
            kept.inviter_user_id.as_deref(),
            Some("inv"),
            "inviter 快照仍在"
        );
    }

    /// 管理端只读台账:倒序 + total 与行数同谓词(零「行数与 total 不符」)。
    #[tokio::test]
    async fn admin_ledger_pages_relations_only() {
        let (pool, _dir) = pool().await;
        for (i, invitee) in ["a", "b", "c"].iter().enumerate() {
            let (_id, code) = seed_code(&pool, Some("inv"), 0, None, 100 + i as i64).await;
            let mut tx = pool.begin().await.unwrap();
            consume(&mut tx, &code, invitee, 200 + i as i64)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let (rows, total) = list_relations_paged(&pool, 2, 0).await.unwrap();
        assert_eq!(total, 3);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].invitee_user_id, "c", "新关系在前");
        let (page2, _) = list_relations_paged(&pool, 2, 2).await.unwrap();
        assert_eq!(page2[0].invitee_user_id, "a");
    }

    #[tokio::test]
    async fn all_providers_is_a_conjunction() {
        let (pool, _dir) = pool().await;
        for (i, invitee) in ["a", "b"].iter().enumerate() {
            sqlx::query(
                "INSERT INTO users(id, username, password_hash, created_at, updated_at) \
                 VALUES (?, ?, 'x', 0, 0)",
            )
            .bind(invitee)
            .bind(format!("user-{invitee}"))
            .execute(&pool)
            .await
            .unwrap();
            let (_id, code) = seed_code(&pool, Some("inv"), 0, None, 100 + i as i64).await;
            let mut tx = pool.begin().await.unwrap();
            consume(&mut tx, &code, invitee, 200 + i as i64)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        sqlx::query(
            "INSERT INTO user_oauth_identities(user_id, provider, provider_account_id) \
             VALUES ('a','github','1'),('b','github','2'),('b','google','3')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            count_invitees_with_all(&pool, "inv", &["github".into(), "google".into()])
                .await
                .unwrap(),
            1,
            "only invitee b binds both providers"
        );
        assert_eq!(
            count_invitees_with_all(&pool, "inv", &["github".into()])
                .await
                .unwrap(),
            2
        );
    }
}
