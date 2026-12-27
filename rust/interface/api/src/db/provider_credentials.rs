//! provider_credentials 仓储(RADON_V1 D7;第八十五次业主令④⑤)。
//!
//! **零密文侧表**:密文只住 `channel_credentials.key_cipher`(ADR-RD-05);
//! 本表只存归属(instance/submitter)、展示标签、获取方式、启停与校验时间。
//! 同一 `(instance_id, submitter_user_id)` 可有 N 条活跃凭据 —— 无 UNIQUE 阻断。
//!
//! 明确不建(ADR-RD-07):quality_score / weight / cooldown_until / status 状态机 /
//! credential_events / config_versions。治理件不移植。

use hermes_core_data::TimeStamp;
use hermes_router_db::changes;
use serde::Serialize;
use sqlx::FromRow;

/// DUBNIUM_V1 D4(令④):凭证专业 ID 派生(应用层单源;前缀 `crd_` + UUIDv7)。
pub fn new_credential_uid() -> String {
    format!("crd_{}", uuid::Uuid::now_v7())
}

/// 本人全部已校验凭证 → (实例专业 ID `pi_<uuid7>`, 凭证可见性)。
///
/// WO-165(令⑤):实例外部标识换轨后,奖励证据必须按 `instance_uid` 匹配,
/// 数值 `instance_id` 只作内部 FK;本函数是营销「提交凭证」条件的唯一证据面。
pub async fn verified_instance_pairs_of(
    pool: &sqlx::SqlitePool,
    user_id: &str,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT pi.instance_uid, pc.visibility \
         FROM provider_credentials pc JOIN provider_instances pi ON pi.id = pc.instance_id \
         WHERE pc.submitter_user_id = ? AND pc.validated_at IS NOT NULL \
         ORDER BY pi.instance_uid",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ProviderCredentialRow {
    pub id: i64,
    /// DUBNIUM_V1 D4:专业 ID(`crd_<uuidv7>`)。
    pub credential_uid: String,
    pub instance_id: i64,
    pub channel_credential_id: i64,
    pub submitter_user_id: String,
    pub label: String,
    pub auth_method: String,
    /// UNQUADPENTIUM_V1 令③:可见性('private' = 仅权利人可被撮合 / 'public' = 平台开放)。
    pub visibility: String,
    pub account_key: Option<String>,
    pub is_active: i64,
    pub validated_at: Option<i64>,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

impl ProviderCredentialRow {
    pub(crate) fn changed(&self, pool: &hermes_router_db::Pool) {
        changes::credentials(pool, &self.submitter_user_id, self.instance_id);
    }

    pub fn is_active(&self) -> bool {
        self.is_active != 0
    }
}

/// 用户/管理端列表行(密文零出参;`key_hint` 仅末四位)。
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ProviderCredentialView {
    pub id: i64,
    /// DUBNIUM_V1 D4:专业 ID(`crd_<uuidv7>`;对外 DTO `id` 语义位载体)。
    pub credential_uid: String,
    pub instance_id: i64,
    /// DUBNIUM_V1 D4:实例引用 = 专业 ID(`pi_<uuidv7>`;对外 DTO `instance_id` 语义位载体)。
    pub instance_uid: String,
    pub instance_slug: String,
    pub instance_display_name: String,
    pub driver_name: String,
    pub channel_credential_id: i64,
    pub submitter_user_id: String,
    pub submitter_username: String,
    pub label: String,
    pub auth_method: String,
    /// UNQUADPENTIUM_V1 令③:可见性('private'/'public';缺省 'public')。
    pub visibility: String,
    pub account_key: Option<String>,
    pub is_active: i64,
    pub validated_at: Option<i64>,
    pub key_hint: String,
    pub kind: String,
    pub oauth_provider_id: Option<String>,
    pub expires_at: Option<i64>,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
    /// OGANESSON_V1 T3.5:凭证调度三事实(来自 channel_credentials)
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

const VIEW_SELECT: &str =
    "SELECT pc.id, pc.credential_uid, pc.instance_id, pi.instance_uid, pi.slug AS instance_slug, \
     pi.display_name AS instance_display_name, pi.driver_name, pi.channel_id, pc.channel_credential_id, \
     pc.submitter_user_id, COALESCE(u.username, pc.submitter_user_id) AS submitter_username, \
     cc.label, pc.auth_method, pc.visibility, cc.account_key, cc.is_active, pc.validated_at, \
     cc.key_hint, cc.kind, cc.oauth_provider_id, cc.expires_at, pc.created_at, pc.updated_at, \
     cc.priority, cc.weight, cc.position, \
     cc.max_concurrency, cc.rpm, cc.tpm \
     FROM provider_credentials pc \
     JOIN provider_instances pi ON pi.id = pc.instance_id \
     JOIN channel_credentials cc ON cc.id = pc.channel_credential_id \
     LEFT JOIN users u ON u.id = pc.submitter_user_id";

const ROW_SELECT: &str =
    "SELECT pc.id, pc.credential_uid, pc.instance_id, pc.channel_credential_id, \
    pc.submitter_user_id, cc.label, pc.auth_method, pc.visibility, cc.account_key, cc.is_active, \
    pc.validated_at, pc.created_at, pc.updated_at FROM provider_credentials pc \
    JOIN channel_credentials cc ON cc.id = pc.channel_credential_id";

#[derive(Debug, Clone)]
pub struct ProviderCredentialInsert<'a> {
    pub instance_id: i64,
    pub channel_id: i64,
    pub submitter_user_id: &'a str,
    pub label: &'a str,
    pub auth_method: &'a str,
    /// UNQUADPENTIUM_V1 令③:'private' | 'public'(空串/其它 = 调用侧已校验;缺省 public)。
    pub visibility: &'a str,
    pub account_key: Option<&'a str>,
    /// 明文只在本调用内存在;落库前以 `hermes-router:credential:{id}` AAD 密封。
    pub secret: &'a str,
    pub oauth_provider_id: Option<&'a str>,
    pub refresh_secret: Option<&'a str>,
    pub expires_at: Option<i64>,
    pub oauth_meta: &'a str,
    pub validated_at: Option<i64>,
    /// 主密钥(装配层注入;本层零全局单例读取)。
    pub master_secret: &'a str,
}

/// 管理端“渠道凭证”旁路的归属补齐：凭证仅对提供商实例负责。
/// 调用方必须先确认该渠道有实例；DB 触发器校验渠道一致性。
pub async fn attach_ownership_tx(
    conn: &mut sqlx::SqliteConnection,
    instance_id: i64,
    channel_credential_id: i64,
    submitter_user_id: &str,
    auth_method: &str,
    visibility: &str,
) -> Result<i64, sqlx::Error> {
    let now = crate::db::now_epoch();
    sqlx::query_scalar(
        "INSERT INTO provider_credentials \
         (credential_uid, instance_id, channel_credential_id, submitter_user_id, auth_method, \
          visibility, validated_at, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(new_credential_uid())
    .bind(instance_id)
    .bind(channel_credential_id)
    .bind(submitter_user_id)
    .bind(auth_method)
    .bind(if visibility.is_empty() {
        "public"
    } else {
        visibility
    })
    .bind(Some(now))
    .bind(now)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
}

/// 提交凭据:单事务 = 密文行 + 零密文侧表。AAD 新域绑定 credential id
/// (INV-RD-08;旧 `hermes-router:channel:{id}` 只读过渡)。
pub async fn create(
    pool: &sqlx::SqlitePool,
    spec: &ProviderCredentialInsert<'_>,
) -> Result<ProviderCredentialRow, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let out = create_tx(&mut tx, spec).await?;
    tx.commit().await?;
    out.changed(pool);
    Ok(out)
}

/// 事务内创建(幂等键与业务写同事务;`conn` = `&mut *tx`)。
pub async fn create_tx(
    conn: &mut sqlx::SqliteConnection,
    spec: &ProviderCredentialInsert<'_>,
) -> Result<ProviderCredentialRow, sqlx::Error> {
    // 业主令（2026-12-11 第二批）：凭证仅对提供商实例负责。归属实例的渠道
    // 必须与密文行所属渠道一致；DB 触发器是兜底，这里给出可归因的业务错误。
    let owner_channel: Option<i64> =
        sqlx::query_scalar("SELECT channel_id FROM provider_instances WHERE id = ?")
            .bind(spec.instance_id)
            .fetch_optional(&mut *conn)
            .await?;
    if owner_channel != Some(spec.channel_id) {
        return Err(sqlx::Error::Protocol(
            "provider_credential_instance_channel_mismatch".into(),
        ));
    }
    // 先落占位密文行拿到 id,再以 id 为 AAD 密封(单事务内两步,失败整体回滚)。
    let row =
        crate::db::channel_credentials::create(&mut *conn, spec.channel_id, spec.label, &[], "")
            .await?;
    let cipher = hermes_router_platform::crypto::credential_secret::encrypt(
        spec.master_secret,
        row.id,
        spec.secret,
    )
    .map_err(|e| sqlx::Error::Protocol(format!("credential seal failed: {e}")))?;
    let refresh_cipher = match spec.refresh_secret {
        Some(secret) => Some(
            hermes_router_platform::crypto::credential_secret::encrypt(
                spec.master_secret,
                row.id,
                secret,
            )
            .map_err(|e| sqlx::Error::Protocol(format!("refresh seal failed: {e}")))?,
        ),
        None => None,
    };
    let hint = hermes_router_platform::crypto::channel_secret::key_hint(spec.secret);
    sqlx::query(
        // S06(G7-T3,附录 I F11):account_key 并入同条 set-based UPDATE(旧两枪同表)。
        "UPDATE channel_credentials SET key_cipher = ?, key_hint = ?, kind = ?, \
         oauth_provider_id = ?, refresh_token_cipher = ?, expires_at = ?, oauth_meta = ?, \
         account_key = ? \
         WHERE id = ?",
    )
    .bind(&cipher)
    .bind(&hint)
    .bind(if spec.oauth_provider_id.is_some() {
        "oauth"
    } else {
        "apikey"
    })
    .bind(spec.oauth_provider_id)
    .bind(refresh_cipher.as_deref())
    .bind(spec.expires_at)
    .bind(spec.oauth_meta)
    .bind(spec.account_key)
    .bind(row.id)
    .execute(&mut *conn)
    .await?;
    let now = crate::db::now_epoch();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO provider_credentials \
         (credential_uid, instance_id, channel_credential_id, submitter_user_id, auth_method, \
          visibility, validated_at, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(new_credential_uid())
    .bind(spec.instance_id)
    .bind(row.id)
    .bind(spec.submitter_user_id)
    .bind(spec.auth_method)
    .bind(if spec.visibility.is_empty() {
        "public"
    } else {
        spec.visibility
    })
    .bind(spec.validated_at)
    .bind(now)
    .bind(now)
    .fetch_one(&mut *conn)
    .await?;
    let out = sqlx::query_as::<_, ProviderCredentialRow>(&format!("{ROW_SELECT} WHERE pc.id = ?"))
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    Ok(out)
}

/// 本人凭证分页(WO-123 令⑨):谓词闭集只引用 pc 列 ⇒ 计数零 JOIN。
/// `instance_id` 可选(用户面按实例筛选;None = 全部)。
pub async fn list_mine_paged(
    pool: &sqlx::SqlitePool,
    submitter_user_id: &str,
    instance_id: Option<i64>,
    q: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ProviderCredentialView>, i64), sqlx::Error> {
    // 分页单源 = data crate run_paged(AP16 D6.2;手写两段 LIMIT/OFFSET 禁回潮)。
    let mut f = hermes_core_data::Filter::new();
    f.cond(
        "pc.submitter_user_id = ?",
        Some(hermes_core_data::Bind::Text(submitter_user_id.to_string())),
    );
    if let Some(id) = instance_id {
        f.cond("pc.instance_id = ?", Some(hermes_core_data::Bind::I64(id)));
    }
    // 业主令 2026-12-11 第二批：备注/掩码模糊搜索（分页内）。
    if let Some(q) = q.filter(|q| !q.trim().is_empty()) {
        let pat = format!("%{}%", q.trim());
        f.cond_binds(
            "(cc.label LIKE ? OR cc.key_hint LIKE ?)",
            vec![
                hermes_core_data::Bind::Text(pat.clone()),
                hermes_core_data::Bind::Text(pat),
            ],
        );
    }
    let page = hermes_router_db::run_paged::<_, ProviderCredentialView>(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!(
                "SELECT COUNT(*) FROM provider_credentials pc \
                 JOIN channel_credentials cc ON cc.id = pc.channel_credential_id{}",
                f.where_sql()
            ),
            list_sql: &format!("{VIEW_SELECT}{} ORDER BY pc.id DESC", f.where_sql()),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

pub async fn list_mine_for_instance(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
    submitter_user_id: &str,
) -> Result<Vec<ProviderCredentialView>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{VIEW_SELECT} WHERE pc.instance_id = ? AND pc.submitter_user_id = ? \
         ORDER BY pc.id DESC"
    ))
    .bind(instance_id)
    .bind(submitter_user_id)
    .fetch_all(pool)
    .await
}

pub async fn list_for_instance(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
) -> Result<Vec<ProviderCredentialView>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{VIEW_SELECT} WHERE pc.instance_id = ? ORDER BY pc.id DESC"
    ))
    .bind(instance_id)
    .fetch_all(pool)
    .await
}

/// 实例凭证分页(WO-123 令⑨;管理端实例面板)。`list_for_instance` 保持全量
/// (probe 凭证选择单源 `platform_credential_first` 需要全集语义)。
pub async fn list_for_instance_paged(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ProviderCredentialView>, i64), sqlx::Error> {
    // 分页单源 = data crate run_paged(AP16)。`list_for_instance` 保持全量
    // (probe 凭证选择单源 `platform_credential_first` 需要全集语义)。
    let mut f = hermes_core_data::Filter::new();
    f.cond(
        "pc.instance_id = ?",
        Some(hermes_core_data::Bind::I64(instance_id)),
    );
    let page = hermes_router_db::run_paged::<_, ProviderCredentialView>(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!(
                "SELECT COUNT(*) FROM provider_credentials pc{}",
                f.where_sql()
            ),
            list_sql: &format!("{VIEW_SELECT}{} ORDER BY pc.id DESC", f.where_sql()),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

pub async fn list_all(
    pool: &sqlx::SqlitePool,
    submitter_user_id: Option<&str>,
) -> Result<Vec<ProviderCredentialView>, sqlx::Error> {
    match submitter_user_id {
        Some(uid) => {
            sqlx::query_as(&format!(
                "{VIEW_SELECT} WHERE pc.submitter_user_id = ? ORDER BY pc.id DESC"
            ))
            .bind(uid)
            .fetch_all(pool)
            .await
        }
        None => {
            sqlx::query_as(&format!("{VIEW_SELECT} ORDER BY pc.id DESC"))
                .fetch_all(pool)
                .await
        }
    }
}

pub async fn find_mine(
    pool: &sqlx::SqlitePool,
    id: i64,
    submitter_user_id: &str,
) -> Result<Option<ProviderCredentialView>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{VIEW_SELECT} WHERE pc.id = ? AND pc.submitter_user_id = ?"
    ))
    .bind(id)
    .bind(submitter_user_id)
    .fetch_optional(pool)
    .await
}

pub async fn find_by_channel_credential(
    pool: &sqlx::SqlitePool,
    channel_credential_id: i64,
) -> Result<Option<ProviderCredentialView>, sqlx::Error> {
    sqlx::query_as(&format!("{VIEW_SELECT} WHERE pc.channel_credential_id = ?"))
        .bind(channel_credential_id)
        .fetch_optional(pool)
        .await
}

pub async fn find_admin(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<Option<ProviderCredentialView>, sqlx::Error> {
    sqlx::query_as(&format!("{VIEW_SELECT} WHERE pc.id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// DUBNIUM_V1 D4:按专业 ID 寻址(REST Path 换轨后的唯一外部寻址形态;属主谓词随语句)。
pub async fn find_mine_by_uid(
    pool: &sqlx::SqlitePool,
    uid: &str,
    submitter_user_id: &str,
) -> Result<Option<ProviderCredentialView>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{VIEW_SELECT} WHERE pc.credential_uid = ? AND pc.submitter_user_id = ?"
    ))
    .bind(uid)
    .bind(submitter_user_id)
    .fetch_optional(pool)
    .await
}

pub async fn find_admin_by_uid(
    pool: &sqlx::SqlitePool,
    uid: &str,
) -> Result<Option<ProviderCredentialView>, sqlx::Error> {
    sqlx::query_as(&format!("{VIEW_SELECT} WHERE pc.credential_uid = ?"))
        .bind(uid)
        .fetch_optional(pool)
        .await
}

/// MENDELEVIUM_V1 D2(令⑧⑨):channel_credential_id → 提交者用户 id 批量解析
/// (生产腿归因单点:生产者 = 凭证提交者;一次 set-based 查询,零 N+1)。
///
/// UNQUADUNIUM_V1 令⑭:凭据一律归属真实用户(`submitter_user_id`),不再存在
/// 「平台所有」形态 ⇒ 所有行都是可解析的生产者。
pub async fn submitters_by_channel_credentials(
    pool: &sqlx::SqlitePool,
    channel_credential_ids: &[i64],
) -> Result<std::collections::HashMap<i64, String>, sqlx::Error> {
    if channel_credential_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let placeholders = vec!["?"; channel_credential_ids.len()].join(", ");
    let sql = format!(
        "SELECT channel_credential_id, submitter_user_id FROM provider_credentials \
         WHERE channel_credential_id IN ({placeholders})"
    );
    let mut q = sqlx::query_as::<_, (i64, String)>(&sql);
    for id in channel_credential_ids {
        q = q.bind(*id);
    }
    Ok(q.fetch_all(pool).await?.into_iter().collect())
}

/// Request-scoped credential attribution, owned by the upstream credential domain.
pub async fn invocation_owners(
    pool: &sqlx::SqlitePool,
    channel_ids_json: &str,
) -> Result<Vec<(i64, String, Option<String>)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT cc.id, pc.submitter_user_id, cc.account_key \
         FROM provider_credentials pc JOIN channel_credentials cc ON cc.id = pc.channel_credential_id \
         WHERE cc.channel_id IN (SELECT value FROM json_each(?))",
    )
    .bind(channel_ids_json)
    .fetch_all(pool)
    .await
}

pub async fn account_keys_by_channel_credentials(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
) -> Result<std::collections::HashMap<i64, String>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    let sql = format!("SELECT pc.channel_credential_id, cc.account_key FROM provider_credentials pc JOIN channel_credentials cc ON cc.id = pc.channel_credential_id WHERE cc.account_key IS NOT NULL AND pc.channel_credential_id IN ({placeholders})");
    let mut query = sqlx::query_as::<_, (i64, String)>(&sql);
    for id in ids {
        query = query.bind(id);
    }
    Ok(query.fetch_all(pool).await?.into_iter().collect())
}

/// 归属校验:返回 (instance_id, channel_credential_id) —— 不泄露他人存在性。
/// DUBNIUM_V1 D4:按专业 ID 解归属(uid 解行 → 复用 int 实现)。
pub async fn resolve_owner_by_uid(
    pool: &sqlx::SqlitePool,
    uid: &str,
) -> Result<Option<(i64, i64, String)>, sqlx::Error> {
    let Some(row) = sqlx::query_as::<_, ProviderCredentialRow>(&format!(
        "{ROW_SELECT} WHERE pc.credential_uid = ?"
    ))
    .bind(uid)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    resolve_owner(pool, row.id).await
}

pub async fn resolve_owner(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<Option<(i64, i64, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT instance_id, channel_credential_id, submitter_user_id \
         FROM provider_credentials WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// DUBNIUM_V1 D4:按专业 ID 的属主更新(Path 换轨后唯一外部入口;内部实现复用
/// int 谓词语义 —— 先按 uid 解出行再以行内 id 收口,禁第二份 UPDATE SQL)。
pub async fn update_mine_by_uid(
    pool: &sqlx::SqlitePool,
    uid: &str,
    submitter_user_id: &str,
    label: Option<&str>,
    is_active: Option<bool>,
    visibility: Option<&str>,
) -> Result<Option<ProviderCredentialRow>, sqlx::Error> {
    let Some(row) = sqlx::query_as::<_, ProviderCredentialRow>(&format!(
        "{ROW_SELECT} WHERE pc.credential_uid = ? AND pc.submitter_user_id = ?"
    ))
    .bind(uid)
    .bind(submitter_user_id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    update_mine(
        pool,
        row.id,
        submitter_user_id,
        label,
        is_active,
        visibility,
    )
    .await
}

pub async fn update_mine(
    pool: &sqlx::SqlitePool,
    id: i64,
    submitter_user_id: &str,
    label: Option<&str>,
    is_active: Option<bool>,
    visibility: Option<&str>,
) -> Result<Option<ProviderCredentialRow>, sqlx::Error> {
    let Some(row) = sqlx::query_as::<_, ProviderCredentialRow>(&format!(
        "{ROW_SELECT} WHERE pc.id = ? AND pc.submitter_user_id = ?"
    ))
    .bind(id)
    .bind(submitter_user_id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    let label = label.unwrap_or(&row.label);
    let is_active = is_active.unwrap_or_else(|| row.is_active());
    let visibility = visibility.unwrap_or(&row.visibility);
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "UPDATE provider_credentials SET updated_at = ?, visibility = ? \
         WHERE id = ? AND submitter_user_id = ?",
    )
    .bind(crate::db::now_epoch())
    .bind(visibility)
    .bind(id)
    .bind(submitter_user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE channel_credentials SET label = ?, is_active = ? WHERE id = ?")
        .bind(label)
        .bind(crate::db::b2i(is_active))
        .bind(row.channel_credential_id)
        .execute(&mut *tx)
        .await?;
    let out = sqlx::query_as::<_, ProviderCredentialRow>(&format!("{ROW_SELECT} WHERE pc.id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    if let Some(updated) = &out {
        updated.changed(pool);
    }
    Ok(out)
}

/// UNQUADPENTIUM_V1 令③:管理端改凭证可见性(private/public;uid 解行复用)。
pub async fn set_visibility_admin_by_uid(
    pool: &sqlx::SqlitePool,
    uid: &str,
    visibility: &str,
) -> Result<Option<ProviderCredentialRow>, sqlx::Error> {
    let Some(row) = sqlx::query_as::<_, ProviderCredentialRow>(&format!(
        "{ROW_SELECT} WHERE pc.credential_uid = ?"
    ))
    .bind(uid)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    let result =
        sqlx::query("UPDATE provider_credentials SET visibility = ?, updated_at = ? WHERE id = ?")
            .bind(visibility)
            .bind(crate::db::now_epoch())
            .bind(row.id)
            .execute(pool)
            .await?;
    if result.rows_affected() == 0 {
        return Ok(None);
    }
    row.changed(pool);
    sqlx::query_as::<_, ProviderCredentialRow>(&format!("{ROW_SELECT} WHERE pc.id = ?"))
        .bind(row.id)
        .fetch_optional(pool)
        .await
}

/// DUBNIUM_V1 D4:按专业 ID 的管理端启停(uid 解行 → 复用 int 实现)。
pub async fn set_active_admin_by_uid(
    pool: &sqlx::SqlitePool,
    uid: &str,
    is_active: bool,
) -> Result<Option<ProviderCredentialRow>, sqlx::Error> {
    let Some(row) = sqlx::query_as::<_, ProviderCredentialRow>(&format!(
        "{ROW_SELECT} WHERE pc.credential_uid = ?"
    ))
    .bind(uid)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    set_active_admin(pool, row.id, is_active).await
}

pub async fn set_active_admin(
    pool: &sqlx::SqlitePool,
    id: i64,
    is_active: bool,
) -> Result<Option<ProviderCredentialRow>, sqlx::Error> {
    let Some(row) =
        sqlx::query_as::<_, ProviderCredentialRow>(&format!("{ROW_SELECT} WHERE pc.id = ?"))
            .bind(id)
            .fetch_optional(pool)
            .await?
    else {
        return Ok(None);
    };
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("UPDATE provider_credentials SET updated_at = ? WHERE id = ?")
        .bind(crate::db::now_epoch())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE channel_credentials SET is_active = ? WHERE id = ?")
        .bind(crate::db::b2i(is_active))
        .bind(row.channel_credential_id)
        .execute(&mut *tx)
        .await?;
    let out = sqlx::query_as::<_, ProviderCredentialRow>(&format!("{ROW_SELECT} WHERE pc.id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    if let Some(updated) = &out {
        updated.changed(pool);
    }
    Ok(out)
}

/// CALIFORNIUM_V1 D2(CF-06):admin 轮换/改名 —— 原位重密封(row.id 为 AAD,
/// 域不变 ⇒ 无跨行重加密风暴);轮换即清 `validated_at`(旧验证对新密钥失效,
/// 管理员须重新 validate);单事务。label 与 secret 至少一枚(调用方校验)。
pub async fn admin_rotate(
    pool: &sqlx::SqlitePool,
    id: i64,
    label: Option<&str>,
    new_secret: Option<&str>,
    master_secret: &str,
) -> Result<Option<ProviderCredentialRow>, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let Some(view) =
        sqlx::query_as::<_, ProviderCredentialRow>(&format!("{ROW_SELECT} WHERE pc.id = ?"))
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
    else {
        return Ok(None);
    };
    if let Some(secret) = new_secret {
        let cipher = hermes_router_platform::crypto::credential_secret::encrypt(
            master_secret,
            view.channel_credential_id,
            secret,
        )
        .map_err(|e| sqlx::Error::Protocol(format!("credential seal failed: {e}")))?;
        let hint = hermes_router_platform::crypto::channel_secret::key_hint(secret);
        sqlx::query("UPDATE channel_credentials SET key_cipher = ?, key_hint = ? WHERE id = ?")
            .bind(&cipher)
            .bind(&hint)
            .bind(view.channel_credential_id)
            .execute(&mut *tx)
            .await?;
        // 轮换 = 旧验证作废(fail-closed:未重验前不视为已验证)
        sqlx::query("UPDATE provider_credentials SET validated_at = NULL WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(label) = label {
        sqlx::query("UPDATE channel_credentials SET label = ? WHERE id = ?")
            .bind(label)
            .bind(view.channel_credential_id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE provider_credentials SET updated_at = ? WHERE id = ?")
        .bind(crate::db::now_epoch())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    view.changed(pool);
    sqlx::query_as::<_, ProviderCredentialRow>(&format!("{ROW_SELECT} WHERE pc.id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn mark_validated(pool: &sqlx::SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    let rows = sqlx::query_as("UPDATE provider_credentials SET validated_at = ?, updated_at = ? WHERE id = ? RETURNING submitter_user_id, instance_id")
        .bind(crate::db::now_epoch())
        .bind(crate::db::now_epoch())
        .bind(id)
        .fetch_all(pool)
        .await?;
    notify_owners(pool, rows);
    Ok(())
}

/// Same write keyed by the channel credential id (enable/batch-enable paths
/// validate before switching `is_active`).
pub async fn mark_validated_by_channel(
    pool: &sqlx::SqlitePool,
    channel_credential_id: i64,
) -> Result<(), sqlx::Error> {
    let now = crate::db::now_epoch();
    let rows = sqlx::query_as(
        "UPDATE provider_credentials SET validated_at = ?, updated_at = ? WHERE channel_credential_id = ? RETURNING submitter_user_id, instance_id",
    )
    .bind(now)
    .bind(now)
    .bind(channel_credential_id)
    .fetch_all(pool)
    .await?;
    notify_owners(pool, rows);
    Ok(())
}

pub async fn delete_mine(
    pool: &sqlx::SqlitePool,
    id: i64,
    submitter_user_id: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let Some(row) = sqlx::query_as::<_, ProviderCredentialRow>(&format!(
        "{ROW_SELECT} WHERE pc.id = ? AND pc.submitter_user_id = ?"
    ))
    .bind(id)
    .bind(submitter_user_id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    crate::db::channel_credentials::preserve_deleted_identity_tx(
        &mut tx,
        &[row.channel_credential_id],
    )
    .await?;
    // 先删密文行(FK CASCADE 清侧表);历史 call_logs.credential_id SET NULL。
    sqlx::query("DELETE FROM channel_credentials WHERE id = ?")
        .bind(row.channel_credential_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    row.changed(pool);
    Ok(true)
}

pub(crate) fn notify_owners(pool: &hermes_router_db::Pool, owners: Vec<(String, i64)>) {
    for (user, instance) in owners {
        changes::credentials(pool, &user, instance);
    }
}

// Capture the audience before deletion; the ownership row cascades with the credential.
pub(crate) async fn channel_owners<'e>(
    executor: impl sqlx::Executor<'e, Database = sqlx::Sqlite>,
    channel: i64,
    ids: Option<&[i64]>,
) -> sqlx::Result<Vec<(String, i64)>> {
    let mut query = sqlx::QueryBuilder::new(
        "SELECT DISTINCT pc.submitter_user_id, pc.instance_id FROM provider_credentials pc \
         JOIN provider_instances pi ON pi.id = pc.instance_id WHERE pi.channel_id = ",
    );
    query.push_bind(channel);
    if let Some(ids) = ids {
        query.push(" AND pc.channel_credential_id IN (");
        let mut values = query.separated(", ");
        for id in ids {
            values.push_bind(*id);
        }
        values.push_unseparated(")");
    }
    query.build_query_as().fetch_all(executor).await
}

/// FERMIUM_V1 D6(业主令⑦):用户凭证批量启停 —— set-based 单语句(`IN`
/// 一次成型,消 N 次独立写锁窗口;所有权谓词随语句 —— 跨属主/平台引导行
/// 零触碰,计数只含本人命中)。
/// DUBNIUM_V1 D4:专业 ID 集 → 行 id 集(单查 set-based;`IN` 占位符同批纪律)。
pub async fn ids_for_uids(
    pool: &sqlx::SqlitePool,
    uids: &[String],
) -> Result<Vec<i64>, sqlx::Error> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = std::iter::repeat_n("?", uids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql =
        format!("SELECT id FROM provider_credentials WHERE credential_uid IN ({placeholders})");
    let mut q = sqlx::query_scalar::<_, i64>(&sql);
    for uid in uids {
        q = q.bind(uid);
    }
    q.fetch_all(pool).await
}

pub async fn batch_set_active_mine(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
    submitter_user_id: &str,
    is_active: bool,
) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    // 占位符按 ids 长度成型(`format!` 单语句;ids 已去重 i64,值仍走 bind ——
    // QueryBuilder separated 形态在本面实测合成位序异常,弃用,语料留任务书)。
    let placeholders = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE channel_credentials SET is_active = ? WHERE id IN (SELECT channel_credential_id FROM provider_credentials WHERE submitter_user_id = ? AND id IN ({placeholders})) \
         RETURNING (SELECT submitter_user_id FROM provider_credentials WHERE channel_credential_id = channel_credentials.id), \
                   (SELECT instance_id FROM provider_credentials WHERE channel_credential_id = channel_credentials.id)"
    );
    let mut q = sqlx::query_as(&sql)
        .bind(if is_active { 1i64 } else { 0i64 })
        .bind(submitter_user_id);
    for id in ids {
        q = q.bind(id);
    }
    let owners = q.fetch_all(pool).await?;
    let count = owners.len() as u64;
    notify_owners(pool, owners);
    Ok(count)
}

/// FERMIUM_V1 D6(业主令⑦):用户凭证批量删除 —— 与单条 `delete_mine` 同语义
/// 的集合形态:先取本人行(平台引导行不可由用户域删),密文行单事务 `IN` 删
/// (FK CASCADE 清侧表;历史 call_logs.credential_id SET NULL)。
pub async fn batch_delete_mine(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
    submitter_user_id: &str,
) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sel_sql = format!(
        "SELECT channel_credential_id, submitter_user_id, instance_id FROM provider_credentials \
         WHERE submitter_user_id = ? AND id IN ({placeholders})"
    );
    let mut sel = sqlx::query_as::<_, (i64, String, i64)>(&sel_sql).bind(submitter_user_id);
    for id in ids {
        sel = sel.bind(id);
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let rows = sel.fetch_all(&mut *tx).await?;
    let cc_ids: Vec<i64> = rows.iter().map(|row| row.0).collect();
    if cc_ids.is_empty() {
        return Ok(0);
    }
    let del_placeholders = std::iter::repeat_n("?", cc_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let del_sql = format!("DELETE FROM channel_credentials WHERE id IN ({del_placeholders})");
    let mut del = sqlx::query(&del_sql);
    for cc_id in &cc_ids {
        del = del.bind(cc_id);
    }
    crate::db::channel_credentials::preserve_deleted_identity_tx(&mut tx, &cc_ids).await?;
    let n = del.execute(&mut *tx).await?.rows_affected();
    tx.commit().await?;
    for (_, user, instance) in rows {
        changes::credentials(pool, &user, instance);
    }
    Ok(n)
}

/// WO-118 令④(业主令文):管理端凭证批量启停 —— `batch_set_active_mine` 的
/// admin 全域形态(无属主谓词,平台引导行同面)。set-based 单语句。
pub async fn batch_set_active_admin(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
    is_active: bool,
) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE channel_credentials SET is_active = ? WHERE id IN (SELECT channel_credential_id FROM provider_credentials WHERE id IN ({placeholders})) \
         RETURNING (SELECT submitter_user_id FROM provider_credentials WHERE channel_credential_id = channel_credentials.id), \
                   (SELECT instance_id FROM provider_credentials WHERE channel_credential_id = channel_credentials.id)"
    );
    let mut q = sqlx::query_as(&sql).bind(if is_active { 1i64 } else { 0i64 });
    for id in ids {
        q = q.bind(id);
    }
    let owners = q.fetch_all(pool).await?;
    let count = owners.len() as u64;
    notify_owners(pool, owners);
    Ok(count)
}

/// WO-118 令④:管理端凭证批量删除 —— `batch_delete_mine` 的 admin 全域形态:
/// 先取密文行 id,单事务 `IN` 删(FK CASCADE 清侧表;历史 call_logs SET NULL)。
pub async fn batch_delete_admin(pool: &sqlx::SqlitePool, ids: &[i64]) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sel_sql = format!(
        "SELECT channel_credential_id, submitter_user_id, instance_id FROM provider_credentials WHERE id IN ({placeholders})"
    );
    let mut sel = sqlx::query_as::<_, (i64, String, i64)>(&sel_sql);
    for id in ids {
        sel = sel.bind(id);
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let rows = sel.fetch_all(&mut *tx).await?;
    let cc_ids: Vec<i64> = rows.iter().map(|row| row.0).collect();
    if cc_ids.is_empty() {
        return Ok(0);
    }
    let del_placeholders = std::iter::repeat_n("?", cc_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let del_sql = format!("DELETE FROM channel_credentials WHERE id IN ({del_placeholders})");
    let mut del = sqlx::query(&del_sql);
    for cc_id in &cc_ids {
        del = del.bind(cc_id);
    }
    crate::db::channel_credentials::preserve_deleted_identity_tx(&mut tx, &cc_ids).await?;
    let n = del.execute(&mut *tx).await?.rows_affected();
    tx.commit().await?;
    for (_, user, instance) in rows {
        changes::credentials(pool, &user, instance);
    }
    Ok(n)
}

/// 密文行(仅 reveal/调用期可达;调用方必须已做 owner/admin 校验)。
pub async fn channel_credential(
    pool: &sqlx::SqlitePool,
    channel_credential_id: i64,
) -> Result<Option<crate::db::channel_credentials::ChannelCredentialRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM channel_credentials WHERE id = ?")
        .bind(channel_credential_id)
        .fetch_optional(pool)
        .await
}

// ─── 逐凭证指标(D8;按 submitter 归属,不复用通用 group_by) ─────────────────

#[derive(Debug, Clone, Default, Serialize)]
pub struct CredentialMetrics {
    pub calls: i64,
    pub success_count: i64,
    pub error_count: i64,
    /// 分母 0 = null(UNTRITRIUM 批4;ZENITH D3 退役)
    pub success_rate: Option<f64>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub cost_micros: i64,
    pub ttft_p50_ms: Option<i64>,
    pub ttft_p95_ms: Option<i64>,
    pub latency_p50_ms: Option<i64>,
    pub latency_p95_ms: Option<i64>,
    pub last_used_at: Option<i64>,
    pub last_error_code: Option<String>,
}

fn percentile(sorted: &[i64], p: f64) -> Option<i64> {
    if sorted.is_empty() {
        return None;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted.get(idx).copied()
}

/// 单凭证指标:调用/Token/费用走 rollup;延迟/首字走明细(Q-8 A)。
pub async fn metrics_for_credential(
    pool: &sqlx::SqlitePool,
    credential_id: i64,
    since: i64,
    until: i64,
) -> Result<CredentialMetrics, sqlx::Error> {
    let (calls, success, client_err, protection, billing, prompt, completion, total, cached, cost): (
        i64, i64, i64, i64, i64, i64, i64, i64, i64, i64,
    ) = sqlx::query_as(
        "SELECT COALESCE(SUM(calls),0), \
                COALESCE(SUM(CASE WHEN status = 1 THEN calls ELSE 0 END),0), \
                COALESCE(SUM(client_error_calls),0), \
                COALESCE(SUM(protection_rejected_calls),0), \
                COALESCE(SUM(billing_error_calls),0), \
                COALESCE(SUM(CASE WHEN status = 1 THEN prompt_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN status = 1 THEN completion_tokens ELSE 0 END),0), \
                COALESCE(SUM(CASE WHEN status = 1 THEN total_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN status = 1 THEN cached_tokens ELSE 0 END),0), \
                COALESCE(SUM(CASE WHEN status = 1 THEN cost_micros ELSE 0 END),0) \
         FROM usage_call_rollup_hourly \
         WHERE credential_id = ? AND hour_ts >= ? AND hour_ts < ? \
           ",
    )
    .bind(credential_id)
    .bind(since)
    .bind(until)
    .fetch_one(pool)
    .await?;
    let rows: Vec<(Option<i64>, Option<i64>, i64)> = sqlx::query_as(
        "SELECT latency_ms, ttft_ms, created_at FROM call_logs \
         WHERE record_type = 'consumption' \
           AND credential_id = ? AND created_at >= ? AND created_at < ? \
         ORDER BY id DESC LIMIT 100000",
    )
    .bind(credential_id)
    .bind(since)
    .bind(until)
    .fetch_all(pool)
    .await?;
    let mut latencies: Vec<i64> = rows.iter().filter_map(|r| r.0).collect();
    let mut ttfts: Vec<i64> = rows.iter().filter_map(|r| r.1).collect();
    latencies.sort_unstable();
    ttfts.sort_unstable();
    let last_used_at = rows.first().map(|r| r.2);
    let last_error_code: Option<String> = sqlx::query_scalar(
        "SELECT error_code FROM call_logs \
         WHERE record_type = 'consumption' AND credential_id = ? \
           AND created_at >= ? AND created_at < ? AND status = 0 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(credential_id)
    .bind(since)
    .bind(until)
    .fetch_optional(pool)
    .await?;
    // UNBITRIUM_V1 D5(业主令⑨):分母同尺(client/protection/billing 扣除;
    // 与 usage_spec::AGG_METRICS 同一判据,禁第二把尺)。
    let denom = calls - client_err - protection - billing;
    Ok(CredentialMetrics {
        calls: denom.max(0),
        success_count: success,
        error_count: denom - success,
        // UNTRITRIUM 批4:分母 0 ⇒ null(报表轨同判)
        success_rate: if denom > 0 {
            Some(success as f64 / denom as f64)
        } else {
            None
        },
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: total,
        cached_tokens: cached,
        cost_micros: cost,
        ttft_p50_ms: percentile(&ttfts, 0.50),
        ttft_p95_ms: percentile(&ttfts, 0.95),
        latency_p50_ms: percentile(&latencies, 0.50),
        latency_p95_ms: percentile(&latencies, 0.95),
        last_used_at,
        last_error_code,
    })
}

/// 我的全部凭证聚合指标(CURIUM D8 / CU-19:**单趟集合式**)。
///
/// 旧形态 = 逐凭证循环点查(N+1:每凭据一次 rollup 聚合 + 一次 10 万行日志扫描),
/// 且两处统计谬误随本重构一并修正:
///   * 分位:旧值 = max(逐凭据 p50/p95) —— 并集分位 ≠ 分位的 max(重尾凭据
///     会把全体 p50 拉到它自己的 p50);现 = **并集**分位(与单凭据版同一算法、
///     同一 `percentile` 原语,只是作用域为该用户全部凭证);
///   * last_error_code:旧值 = 凭证枚举序首个非空(顺序未定义);现 = **最新**
///     失败行的 error_code(id DESC,与单凭据版同口径)。
pub async fn metrics_mine(
    pool: &sqlx::SqlitePool,
    submitter_user_id: &str,
    since: i64,
    until: i64,
) -> Result<CredentialMetrics, sqlx::Error> {
    // 外层列 = rollup/call_logs 的 `credential_id`;子查询侧取
    // provider_credentials.channel_credential_id(两表列名不同,勿混)。
    let scope = "credential_id IN (SELECT channel_credential_id FROM provider_credentials \
         WHERE submitter_user_id = ?)";
    // ① rollup 和(单查)
    let (calls, success, client_err, protection, billing, prompt, completion, total, cached, cost): (
        i64, i64, i64, i64, i64, i64, i64, i64, i64, i64,
    ) = sqlx::query_as(&format!(
        "SELECT COALESCE(SUM(calls),0), \
                COALESCE(SUM(CASE WHEN status = 1 THEN calls ELSE 0 END),0), \
                COALESCE(SUM(client_error_calls),0), \
                COALESCE(SUM(protection_rejected_calls),0), \
                COALESCE(SUM(billing_error_calls),0), \
                COALESCE(SUM(CASE WHEN status = 1 THEN prompt_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN status = 1 THEN completion_tokens ELSE 0 END),0), \
                COALESCE(SUM(CASE WHEN status = 1 THEN total_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN status = 1 THEN cached_tokens ELSE 0 END),0), \
                COALESCE(SUM(CASE WHEN status = 1 THEN cost_micros ELSE 0 END),0) \
         FROM usage_call_rollup_hourly \
         WHERE {scope} AND hour_ts >= ? AND hour_ts < ? \
           "
    ))
    .bind(submitter_user_id)
    .bind(since)
    .bind(until)
    .fetch_one(pool)
    .await?;
    // ② call_logs 并集扫描(单查;行数帽 = 单凭据版同量级)
    type MetricScanRow = (Option<i64>, Option<i64>, i64, i64, Option<String>);
    let rows: Vec<MetricScanRow> = sqlx::query_as(&format!(
        "SELECT latency_ms, ttft_ms, created_at, status, error_code FROM call_logs \
         WHERE record_type = 'consumption' AND {scope} \
           AND created_at >= ? AND created_at < ? \
         ORDER BY id DESC LIMIT 100000"
    ))
    .bind(submitter_user_id)
    .bind(since)
    .bind(until)
    .fetch_all(pool)
    .await?;
    let mut latencies: Vec<i64> = rows.iter().filter_map(|r| r.0).collect();
    let mut ttfts: Vec<i64> = rows.iter().filter_map(|r| r.1).collect();
    latencies.sort_unstable();
    ttfts.sort_unstable();
    let last_used_at = rows.first().map(|r| r.2);
    // ③ 最新失败码(并集口径:最新失败行的 error_code)
    let last_error_code: Option<String> = rows
        .iter()
        .find(|r| r.3 == 0 && r.4.is_some())
        .and_then(|r| r.4.clone());
    // UNBITRIUM_V1 D5(业主令⑨):分母同尺(client/protection/billing 扣除;
    // 与 usage_spec::AGG_METRICS 同一判据,禁第二把尺)。
    let denom = calls - client_err - protection - billing;
    Ok(CredentialMetrics {
        calls: denom.max(0),
        success_count: success,
        error_count: denom - success,
        // UNTRITRIUM 批4:分母 0 ⇒ null(报表轨同判)
        success_rate: if denom > 0 {
            Some(success as f64 / denom as f64)
        } else {
            None
        },
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: total,
        cached_tokens: cached,
        cost_micros: cost,
        ttft_p50_ms: percentile(&ttfts, 0.50),
        ttft_p95_ms: percentile(&ttfts, 0.95),
        latency_p50_ms: percentile(&latencies, 0.50),
        latency_p95_ms: percentile(&latencies, 0.95),
        last_used_at,
        last_error_code,
    })
}

/// 管理端全局凭据列表(可按实例/提交者筛选;含平台引导凭据)。
/// 管理端全局凭据分页(WO-123 令⑨;含平台引导凭据;可按实例/提交者筛选)。
pub async fn list_admin_filtered_paged(
    pool: &sqlx::SqlitePool,
    instance_id: Option<i64>,
    submitter_user_id: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ProviderCredentialView>, i64), sqlx::Error> {
    // 分页单源 = data crate run_paged(AP16;含平台引导凭据,可按实例/提交者筛选)。
    let mut f = hermes_core_data::Filter::new();
    if let Some(id) = instance_id {
        f.cond("pc.instance_id = ?", Some(hermes_core_data::Bind::I64(id)));
    }
    if let Some(uid) = submitter_user_id {
        f.cond(
            "pc.submitter_user_id = ?",
            Some(hermes_core_data::Bind::Text(uid.to_string())),
        );
    }
    let page = hermes_router_db::run_paged::<_, ProviderCredentialView>(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!(
                "SELECT COUNT(*) FROM provider_credentials pc{}",
                f.where_sql()
            ),
            list_sql: &format!("{VIEW_SELECT}{} ORDER BY pc.id DESC", f.where_sql()),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

#[cfg(test)]
mod lawrencium_tests {
    use super::submitters_by_channel_credentials;

    /// UNQUADUNIUM_V1 令⑭:凭据归属真实用户 ⇒ 批量解析对每行都返回其提交者。
    #[tokio::test]
    async fn every_credential_resolves_its_submitter() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE provider_credentials (\
               channel_credential_id INTEGER NOT NULL, \
               submitter_user_id TEXT NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO provider_credentials VALUES \
             (11, 'user-a'), (12, 'admin'), (13, 'user-b')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let map = submitters_by_channel_credentials(&pool, &[11, 12, 13])
            .await
            .unwrap();
        assert_eq!(map.get(&11).map(String::as_str), Some("user-a"));
        assert_eq!(map.get(&12).map(String::as_str), Some("admin"));
        assert_eq!(map.get(&13).map(String::as_str), Some("user-b"));
    }
}
