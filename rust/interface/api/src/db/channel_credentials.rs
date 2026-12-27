//! channel_credentials 仓储(RECTIFY_V1 §5.2,迁移 008):
//! 渠道密钥池 —— AES-256-GCM 密文 + 末 4 位 hint + is_active。
//! DUBNIUM D8 域单源:密文 AAD = `hermes-router:credential:{id}`(凭据行 id;
//! 旧渠道域 `hermes-router:channel:{id}` 存量由启动重加密钩子一次归位,运行期
//! 零消费);解密可达点白名单(C-5)不变:
//! invoker.rs(调用期轮询)+ crypto.rs(原语)+ api/admin.rs(管理端 CRUD/reveal)。

use hermes_core_data::TimeStamp;
use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ChannelCredentialRow {
    pub id: i64,
    pub channel_id: i64,
    pub label: String,
    /// 密文零序列化(与 refresh_token_cipher 同纪律;出参只走 `public_credential` 白名单)。
    #[serde(skip)]
    pub key_cipher: Vec<u8>,
    pub key_hint: String,
    pub is_active: i64,
    pub created_at: TimeStamp,
    /// FOUNDRY_V1 D1:凭据种类 = `apikey`(手填/存量恒此)‖ `oauth`(上游授权铸造)
    pub kind: String,
    /// FOUNDRY_V1 D1:铸造该凭据的上游 OAuth 提供方 id(Non-OAuth 行 = NULL)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oauth_provider_id: Option<String>,
    /// FOUNDRY_V1 D1:refresh_token 密文(AES-GCM,AAD 同 access 域;**密文零序列化**)
    #[serde(skip)]
    pub refresh_token_cipher: Option<Vec<u8>>,
    /// FOUNDRY_V1 D1:access_token 到期(epoch 秒 UTC;NULL = 上游未声明 ⇒ 不刷新)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// FOUNDRY_V1 D1:厂商自有身份材料 JSON(厂商私有键;底座不解析)
    #[serde(default)]
    pub oauth_meta: String,
    /// ── PRASEODYMIUM_V1 D5(072 列):账号边界注记(ADR-P4)──
    /// NULL = 每凭据独立(现状语义,回滚位);同值 = 共享账号级冷却窗
    #[serde(skip_serializing_if = "Option::is_none")]
    #[sqlx(default)]
    pub account_key: Option<String>,
    /// ── OGANESSON_V1 T3.1:凭证调度三事实(渠道 `credential_policy` 的输入)──
    /// 优先级(越大越先)、权重(`weighted` 层内份额)、位置(同优先级同权重时的稳定序)。
    #[sqlx(default)]
    pub priority: i64,
    #[sqlx(default)]
    pub weight: i64,
    #[sqlx(default)]
    pub position: i64,
    #[sqlx(default)]
    pub max_concurrency: i64,
    #[sqlx(default)]
    pub rpm: i64,
    #[sqlx(default)]
    pub tpm: i64,
}

impl ChannelCredentialRow {
    pub fn is_active(&self) -> bool {
        self.is_active != 0
    }

    /// FOUNDRY_V1 D1:是否 OAuth 铸造凭据(决定刷新/重授权治理路径与 reveal 语义)
    pub fn is_oauth(&self) -> bool {
        self.kind == "oauth"
    }

    /// FOUNDRY_V1 D1:access_token 是否已过期(无到期声明 = 永不过期)。
    /// 刷新预检单源;`now` 由调用方传(V2 时间单源:epoch 秒 UTC)。
    pub fn is_expired(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|at| at <= now)
    }
}

pub async fn list_for_channel(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<Vec<ChannelCredentialRow>, sqlx::Error> {
    // 名称序(CRAFT_V1 D6):label NOCASE;调用期轮询序(list_active)保持 id ASC 不变
    sqlx::query_as(
        "SELECT * FROM channel_credentials WHERE channel_id = ? \
         ORDER BY COALESCE(label,'') COLLATE NOCASE, id ASC",
    )
    .bind(channel_id)
    .fetch_all(pool)
    .await
}

/// 调用期:仅活跃**且未过期**凭据,轮询序(id ASC 稳定序)。
///
/// OBSIDIAN_V2 D5 到期闸:`expires_at` 只对 OAuth 行有义(apikey 行恒 NULL ⇒ 零影响)。
/// 原形态把已过期的上游令牌照样轮上出网 = 用户看到的是一次次上游 401,
/// 而治理侧「已过期」这件事在数据层完全隐身(`is_expired`/`list_oauth` 生产零调用)。
pub async fn list_active(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<Vec<ChannelCredentialRow>, sqlx::Error> {
    let now = hermes_core_primitives::time::now_epoch();
    sqlx::query_as(
        "SELECT * FROM channel_credentials \
         WHERE channel_id = ? AND is_active = 1 \
           AND (expires_at IS NULL OR expires_at > ?) \
         ORDER BY id ASC",
    )
    .bind(channel_id)
    .bind(now)
    .fetch_all(pool)
    .await
}

pub async fn count_active(pool: &sqlx::SqlitePool, channel_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_credentials WHERE channel_id = ? AND is_active = 1",
    )
    .bind(channel_id)
    .fetch_one(pool)
    .await
}

/// APOGEE_V1 D1.5:页内批量活跃凭据计数(单发 `GROUP BY`;N+1 清算)。
/// 语义与逐渠道 [`count_active`] 等价;缺省 0。
pub async fn count_active_for(
    pool: &sqlx::SqlitePool,
    channel_ids: &[i64],
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let mut out = std::collections::HashMap::new();
    if channel_ids.is_empty() {
        return Ok(out);
    }
    let mut f = hermes_core_data::Filter::new();
    f.cond("is_active = 1", None);
    f.cond_in(
        "channel_id",
        channel_ids
            .iter()
            .copied()
            .map(hermes_core_data::Bind::I64)
            .collect(),
    );
    let sql = format!(
        "SELECT channel_id, COUNT(*) FROM channel_credentials{} GROUP BY channel_id",
        f.where_sql()
    );
    let rows: Vec<(i64, i64)> = hermes_router_db::bind_filter(sqlx::query_as(&sql), &f)
        .fetch_all(pool)
        .await?;
    for (id, n) in rows {
        out.insert(id, n);
    }
    Ok(out)
}

pub async fn find_by_id(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
    id: i64,
) -> Result<Option<ChannelCredentialRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM channel_credentials WHERE id = ? AND channel_id = ?")
        .bind(id)
        .bind(channel_id)
        .fetch_optional(pool)
        .await
}

/// 新增密钥(cipher/hint 由 api 层加密后传入;执行器泛型支持事务内落行)。
pub async fn create<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    label: &str,
    key_cipher: &[u8],
    key_hint: &str,
) -> Result<ChannelCredentialRow, sqlx::Error> {
    sqlx::query_as::<_, ChannelCredentialRow>(
        "INSERT INTO channel_credentials (channel_id, label, key_cipher, key_hint, position) \
         VALUES (?, ?, ?, ?, \
            (SELECT COALESCE(MAX(position), -1) + 1 FROM channel_credentials \
             WHERE channel_id = ?)) RETURNING *",
    )
    .bind(channel_id)
    .bind(label)
    .bind(key_cipher)
    .bind(key_hint)
    .bind(channel_id)
    .fetch_one(executor)
    .await
}

/// FOUNDRY_V1 D1:新增 **OAuth 铸造**凭据。密文全部由 api 层加密后传入
/// (access 与 refresh 同 AAD 域 `hermes-router:credential:{credential_id}`,
/// DUBNIUM D8 域单源;C-5 白名单不变);
/// `expires_at` = None ⇒ 上游未声明过期(不做刷新)。
#[allow(clippy::too_many_arguments)]
pub async fn create_oauth<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    label: &str,
    access_cipher: &[u8],
    access_hint: &str,
    provider_id: &str,
    refresh_cipher: Option<&[u8]>,
    expires_at: Option<i64>,
    oauth_meta: &str,
) -> Result<ChannelCredentialRow, sqlx::Error> {
    sqlx::query_as::<_, ChannelCredentialRow>(
        "INSERT INTO channel_credentials \
             (channel_id, label, key_cipher, key_hint, kind, oauth_provider_id, \
              refresh_token_cipher, expires_at, oauth_meta, position) \
         VALUES (?, ?, ?, ?, 'oauth', ?, ?, ?, ?, \
            (SELECT COALESCE(MAX(position), -1) + 1 FROM channel_credentials \
             WHERE channel_id = ?)) RETURNING *",
    )
    .bind(channel_id)
    .bind(label)
    .bind(access_cipher)
    .bind(access_hint)
    .bind(provider_id)
    .bind(refresh_cipher)
    .bind(expires_at)
    .bind(oauth_meta)
    .bind(channel_id)
    .fetch_one(executor)
    .await
}

/// FOUNDRY_V1 D1:OAuth 刷新回写(access 密文必换;refresh 上游未回新值时
/// 传 None = **保留原密文**;过期同步推进)。
pub async fn apply_oauth_tokens<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    id: i64,
    access_cipher: &[u8],
    access_hint: &str,
    refresh_cipher: Option<&[u8]>,
    expires_at: Option<i64>,
) -> Result<Option<ChannelCredentialRow>, sqlx::Error> {
    // COALESCE 位:refresh 缺省 = 保留(上游常只在首次授权发 refresh_token)
    let mut rows = sqlx::query_as::<_, ChannelCredentialRow>(
        "UPDATE channel_credentials \
            SET key_cipher = ?, key_hint = ?, \
                refresh_token_cipher = COALESCE(?, refresh_token_cipher), \
                expires_at = COALESCE(?, expires_at) \
          WHERE id = ? AND channel_id = ? AND kind = 'oauth' RETURNING *",
    )
    .bind(access_cipher)
    .bind(access_hint)
    .bind(refresh_cipher)
    .bind(expires_at)
    .bind(id)
    .bind(channel_id)
    .fetch_all(executor)
    .await?;
    Ok(rows.pop())
}

/// FOUNDRY_V1 D1:清理 refresh 密文为空的过期 OAuth 行前置查询(治理可见性用;
/// 按渠道取 OAuth 行,管理端「重新授权」清单)。
pub async fn list_oauth(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<Vec<ChannelCredentialRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM channel_credentials WHERE channel_id = ? AND kind = 'oauth' \
         ORDER BY COALESCE(label,'') COLLATE NOCASE, id ASC",
    )
    .bind(channel_id)
    .fetch_all(pool)
    .await
}

/// PATCH 语义:label/is_active/priority/weight/position 显式更新;
/// key_cipher 非空 = 重写(连带 hint)。
/// FORGE_V1 D5:Executor 泛型(批量事务内可用)。
#[allow(clippy::too_many_arguments)]
pub async fn update<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    id: i64,
    label: Option<&str>,
    key_cipher: Option<&[u8]>,
    key_hint: Option<&str>,
    is_active: Option<bool>,
    scheduling: CredentialScheduling,
) -> Result<Option<ChannelCredentialRow>, sqlx::Error> {
    sqlx::query_as::<_, ChannelCredentialRow>(
        "UPDATE channel_credentials SET \
         label = COALESCE(?, label), \
         key_cipher = COALESCE(?, key_cipher), \
         key_hint = COALESCE(?, key_hint), \
         is_active = COALESCE(?, is_active), \
         priority = COALESCE(?, priority), \
         weight = COALESCE(?, weight), \
         position = COALESCE(?, position), \
         max_concurrency = COALESCE(?, max_concurrency), \
         rpm = COALESCE(?, rpm), \
         tpm = COALESCE(?, tpm) \
         WHERE id = ? AND channel_id = ? RETURNING *",
    )
    .bind(label)
    .bind(key_cipher)
    .bind(key_hint)
    .bind(is_active.map(crate::db::b2i))
    .bind(scheduling.priority)
    .bind(scheduling.weight)
    .bind(scheduling.position)
    .bind(scheduling.max_concurrency)
    .bind(scheduling.rpm)
    .bind(scheduling.tpm)
    .bind(id)
    .bind(channel_id)
    .fetch_optional(executor)
    .await
}

/// OGANESSON_V1 T3.5:仅更新调度三字段(按行 id;provider-credentials 管理面入口)。
pub async fn set_scheduling(
    pool: &hermes_router_db::Pool,
    id: i64,
    scheduling: CredentialScheduling,
) -> Result<Option<ChannelCredentialRow>, sqlx::Error> {
    let mut rows = sqlx::query_as(
        "UPDATE channel_credentials SET \
         priority = COALESCE(?, priority), \
         weight = COALESCE(?, weight), \
         position = COALESCE(?, position), \
         max_concurrency = COALESCE(?, max_concurrency), \
         rpm = COALESCE(?, rpm), \
         tpm = COALESCE(?, tpm) \
         WHERE id = ? RETURNING *",
    )
    .bind(scheduling.priority)
    .bind(scheduling.weight)
    .bind(scheduling.position)
    .bind(scheduling.max_concurrency)
    .bind(scheduling.rpm)
    .bind(scheduling.tpm)
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(rows.pop())
}

/// OGANESSON_V1 T3.1:[`update`] 的调度字段补丁(`None` = 保留原值)。
#[derive(Debug, Clone, Copy, Default)]
pub struct CredentialScheduling {
    pub priority: Option<i64>,
    pub weight: Option<i64>,
    pub position: Option<i64>,
    pub max_concurrency: Option<i64>,
    pub rpm: Option<i64>,
    pub tpm: Option<i64>,
}

/// DUBNIUM_D8 域单源「占位落行 → 以行 id 为 AAD 重封」的写回步:
/// 原位重写 `key_cipher` + `key_hint`(不动 label/is_active)。
/// Executor 泛型(批量事务内可用);create 占位密文后按返回行 id 密封,
/// 再经本函数写回 —— 一次写锁窗口内完成,禁 handler 内联 SQL(C15)。
pub async fn reseal<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    id: i64,
    key_cipher: &[u8],
    key_hint: &str,
) -> Result<u64, sqlx::Error> {
    sqlx::query("UPDATE channel_credentials SET key_cipher = ?, key_hint = ? WHERE id = ? AND channel_id = ?")
        .bind(key_cipher)
        .bind(key_hint)
        .bind(id)
        .bind(channel_id)
        .execute(executor)
        .await
        .map(|r| r.rows_affected())
}

/// 删除前保存标签并在同事务解绑聚合归因。
pub async fn preserve_deleted_identity_tx(
    conn: &mut sqlx::SqliteConnection,
    ids: &[i64],
) -> Result<(), sqlx::Error> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut query = sqlx::QueryBuilder::new(
        "UPDATE call_logs SET credential_label_snapshot = \
         (SELECT label FROM channel_credentials WHERE id = call_logs.credential_id) \
         WHERE NULLIF(credential_label_snapshot, '') IS NULL AND credential_id IN (",
    );
    let mut values = query.separated(", ");
    for id in ids {
        values.push_bind(id);
    }
    values.push_unseparated(")");
    query.build().execute(&mut *conn).await?;
    for id in ids {
        hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
            &mut *conn,
            hermes_router_usage_sqlite::call_logs::UnbindDim::Credential,
            *id,
        )
        .await?;
    }
    Ok(())
}

pub async fn delete(pool: &sqlx::SqlitePool, channel_id: i64, id: i64) -> Result<u64, sqlx::Error> {
    // CURIUM D5(CU-12):删除与归因同步并入同一事务(提交后另起事务留崩溃窗)。
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM channel_credentials WHERE channel_id = ? AND id = ?)",
    )
    .bind(channel_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if !found {
        return Ok(0);
    }
    let owners =
        super::provider_credentials::channel_owners(&mut *tx, channel_id, Some(&[id])).await?;
    preserve_deleted_identity_tx(&mut tx, &[id]).await?;
    let n = delete_exec(&mut *tx, channel_id, id).await?;
    tx.commit().await?;
    super::provider_credentials::notify_owners(pool, owners);
    Ok(n)
}

/// FORGE_V1 D5:纯行删除(Executor 泛型;批量事务内可用,rollup 解绑由
/// 调用方在提交后经 [`delete`] 同款矩阵执行)。
pub async fn delete_exec<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    id: i64,
) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query("DELETE FROM channel_credentials WHERE id = ? AND channel_id = ?")
            .bind(id)
            .bind(channel_id)
            .execute(executor)
            .await?
            .rows_affected(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::test_pool;

    async fn seed_channel(pool: &sqlx::SqlitePool, slug: &str) -> i64 {
        // FERRUM_V1 D3:vendor 名表退役 —— 仓储层建连接,owner 取夹具用户。
        let owner = crate::tests_support::seed_user(pool).await;
        crate::db::channels::create(pool, slug, &owner, "", true, "[]")
            .await
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn crud_last_active_guard_data() {
        let (pool, _dir) = test_pool().await;
        let cid = seed_channel(&pool, "cred-ch").await;
        let k1 = create(&pool, cid, " primary", b"cipher-1", "••••k1")
            .await
            .unwrap();
        let k2 = create(&pool, cid, "backup", b"cipher-2", "••••k2")
            .await
            .unwrap();
        assert_eq!(count_active(&pool, cid).await.unwrap(), 2);
        // OGANESSON_V1 T3.1:创建即末位;调度缺省 = 优先级 0 / 权重 1
        assert_eq!((k1.position, k2.position), (0, 1));
        assert_eq!((k1.priority, k1.weight), (0, 1));

        // PATCH:停用 k2 + 重写 k1 密文
        update(
            &pool,
            cid,
            k2.id,
            None,
            None,
            None,
            Some(false),
            CredentialScheduling {
                priority: Some(5),
                weight: Some(3),
                position: None,
                max_concurrency: None,
                rpm: None,
                tpm: None,
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(count_active(&pool, cid).await.unwrap(), 1);
        let active = list_active(&pool, cid).await.unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, k1.id);
        let k2 = find_by_id(&pool, cid, k2.id).await.unwrap().unwrap();
        assert_eq!(
            (k2.priority, k2.weight, k2.position),
            (5, 3, 1),
            "调度字段可改,未给出的位置保留"
        );

        // 轮询序 = id ASC(不含停用行)
        let updated = update(
            &pool,
            cid,
            k1.id,
            Some("renamed"),
            Some(b"cipher-1b"),
            Some("••••k1b"),
            None,
            Default::default(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(updated.label, "renamed");
        assert_eq!(updated.key_cipher, b"cipher-1b");

        // 属主校验:跨渠道删必须 0 行
        let cid2 = seed_channel(&pool, "cred-ch-2").await;
        assert_eq!(delete(&pool, cid2, k1.id).await.unwrap(), 0);
        assert_eq!(delete(&pool, cid, k1.id).await.unwrap(), 1);
    }
}
