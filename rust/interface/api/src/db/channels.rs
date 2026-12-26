//! channels 仓储(CHANNEL_V1 §3.1:执行腿)。
//!
//! RADON_V1 D10(第八十五次业主令②③④):`channels` 降为**执行腿** ——
//! 平台实例的唯一聚合根 = `provider_instances`;执行腿 owner 恒 NULL。
//! `owner_user_id` / `connection_status` 已由迁移 113 物理退役,
//! `driver_name` 经 `provider_instances` LEFT JOIN 随行(只读派生,非第二真源)。
//!
//! 本模块只保留执行腿/级联/分页所需读模型;所有权审裁(owner 指派/历史)
//! 随旧模式退役。

use hermes_core_data::TimeStamp;
use serde::Serialize;
use sqlx::FromRow;

/// 执行腿读取面(实例驱动名随行;无实例行 = NULL,由调用方按 custom 兜底)。
const CHANNEL_SELECT: &str = "SELECT c.*, pi.driver_name AS driver_name, \
     COALESCE(pi.tls_verify, 1) AS tls_verify \
     FROM channels c LEFT JOIN provider_instances pi ON pi.channel_id = c.id";

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ChannelRow {
    pub id: i64,
    /// 提供商唯一 ID(MERIDIAN_V1 D2,023 列 NOT NULL;展示命名空间,可改)
    pub slug: String,
    /// 渠道自定义 User-Agent(HARDEN_V1 T1.1);空串 = 网关默认 UA
    pub user_agent: String,
    pub is_active: i64,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
    /// FERRUM_V1 D3:连接协议集(JSON 数组文本)
    #[sqlx(default)]
    pub protocols: String,
    /// OGANESSON_V1 T3.1:凭证调度策略(策略是使用方的属性):`rotate`(缺省)|
    /// `ordered`|`weighted`;词表单源 = `hermes_core_routing::planning::ATTEMPT_POLICY_KINDS`。
    #[sqlx(default)]
    pub credential_policy: String,
    /// RADON_V1 D2:实例驱动名(LEFT JOIN 派生;None = 无实例行的历史腿)
    #[sqlx(default)]
    pub driver_name: Option<String>,
    /// WO-156 D8:实例 TLS 证书校验位(1 = 校验;无实例行 = 1)
    #[sqlx(default)]
    pub tls_verify: Option<i64>,
    /// WO-156 D9:实例 UA 策略(built_in/passthrough/gateway_default/custom)
    #[sqlx(default)]
    pub user_agent_strategy: Option<String>,
}

impl ChannelRow {
    pub fn is_active(&self) -> bool {
        self.is_active != 0
    }

    /// 协议集解析(FERRUM_V1 D3):坏串兜底空集。
    pub fn protocols_set(&self) -> Vec<String> {
        serde_json::from_str::<Vec<String>>(&self.protocols).unwrap_or_default()
    }

    /// RADON_V1 D4:调用期驱动解析单点 —— 实例驱动名,缺失时回落 `custom`
    /// (旧库/历史腿的迁移兜底;新实例创建强制 driver_name ∈ 注册表)。
    pub fn resolved_driver_name(&self) -> &str {
        self.driver_name.as_deref().unwrap_or("custom")
    }

    /// WO-156 D8:证书校验缺省开(缺行/脏值 = 1)。
    pub fn tls_verify(&self) -> bool {
        self.tls_verify.unwrap_or(1) != 0
    }

    /// WO-156 D9:UA 策略缺省 built_in(未知值回落 built_in,不猜自定义)。
    pub fn ua_strategy(&self) -> &str {
        match self.user_agent_strategy.as_deref() {
            Some(s @ ("built_in" | "passthrough" | "gateway_default" | "custom")) => s,
            _ => "built_in",
        }
    }
}

/// slug 格式校验(INDIUM_V1 D7 / 改判 C-4,放宽 PORTAL_V2 §5.2.1)。
pub fn is_valid_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    let n = bytes.len();
    if !(2..=32).contains(&n) {
        return false;
    }
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return false;
    }
    if bytes[n - 1] == b'-' {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// 名称 → slug 基础形式:小写化、非法字符折叠为 '-'、压缩连续 '-'、去首尾 '-',
/// 截断至 32 字符后再去尾 '-'。
pub fn slugify(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_dash = true;
    for ch in name.chars() {
        let mapped = if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            Some(ch)
        } else if ch.is_ascii_uppercase() {
            Some(ch.to_ascii_lowercase())
        } else {
            None
        };
        match mapped {
            Some(c) => {
                prev_dash = false;
                out.push(c);
            }
            None => {
                if !prev_dash {
                    out.push('-');
                    prev_dash = true;
                }
            }
        }
    }
    let trimmed = out.trim_matches('-');
    let mut slug: String = trimmed.chars().take(32).collect();
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

pub async fn list(pool: &sqlx::SqlitePool) -> Result<Vec<ChannelRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{CHANNEL_SELECT} ORDER BY c.slug COLLATE NOCASE, c.id"
    ))
    .fetch_all(pool)
    .await
}

/// FERRUM_V1 D3:内置接入点启动对齐数据源 —— `(渠道 id, 协议集原文)`。
pub async fn list_protocol_sets(
    pool: &sqlx::SqlitePool,
) -> Result<Vec<(i64, String)>, sqlx::Error> {
    sqlx::query_as("SELECT id, COALESCE(protocols, '[]') FROM channels ORDER BY id")
        .fetch_all(pool)
        .await
}

pub async fn find_by_id(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<Option<ChannelRow>, sqlx::Error> {
    sqlx::query_as(&format!("{CHANNEL_SELECT} WHERE c.id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// 渠道下物理模型计数(管理端列表/删除保护)。
pub async fn count_models(pool: &sqlx::SqlitePool, channel_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM physical_models WHERE channel_id = ?")
        .bind(channel_id)
        .fetch_one(pool)
        .await
}

/// APOGEE_V1 D1.5:页内批量模型计数(单发 `GROUP BY`;渠道列表 N+1 清算)。
pub async fn count_models_for(
    pool: &sqlx::SqlitePool,
    channel_ids: &[i64],
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let mut out = std::collections::HashMap::new();
    if channel_ids.is_empty() {
        return Ok(out);
    }
    let mut f = hermes_core_data::Filter::new();
    f.cond_in(
        "channel_id",
        channel_ids
            .iter()
            .copied()
            .map(hermes_core_data::Bind::I64)
            .collect(),
    );
    let sql = format!(
        "SELECT channel_id, COUNT(*) FROM physical_models{} GROUP BY channel_id",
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

/// 创建执行腿(RADON_V1:owner 列已退役;`_owner_user_id` 仅为旧调用点签名兼容,
/// 不再落库 —— 新实例由 `provider_instances` 持有所有权)。
pub async fn create<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    slug: &str,
    _owner_user_id: &str,
    user_agent: &str,
    is_active: bool,
    protocols: &str,
) -> Result<ChannelRow, sqlx::Error> {
    // 存量调用点语义:非空 UA = 自定义策略(WO-156 前唯一形态),空 = 内置链。
    let strategy = if user_agent.trim().is_empty() {
        "built_in"
    } else {
        "custom"
    };
    create_with_ua(
        executor,
        slug,
        _owner_user_id,
        user_agent,
        strategy,
        is_active,
        protocols,
    )
    .await
}

/// WO-156 D9:创建执行腿并声明 UA 策略(实例面唯一写路径)。
#[allow(clippy::too_many_arguments)]
pub async fn create_with_ua<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    slug: &str,
    _owner_user_id: &str,
    user_agent: &str,
    user_agent_strategy: &str,
    is_active: bool,
    protocols: &str,
) -> Result<ChannelRow, sqlx::Error> {
    sqlx::query_as::<_, ChannelRow>(
        "INSERT INTO channels (slug, user_agent, user_agent_strategy, is_active, protocols) \
         VALUES (?, ?, ?, ?, ?) RETURNING *, 1 AS tls_verify",
    )
    .bind(slug)
    .bind(user_agent)
    .bind(user_agent_strategy)
    .bind(crate::db::b2i(is_active))
    .bind(protocols)
    .fetch_one(executor)
    .await
}

/// OGANESSON_V1 T3.1:凭证调度策略落列(三值闭集;DB CHECK 兜底,写入口校验在 API 层)。
pub async fn set_credential_policy<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    id: i64,
    kind: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE channels SET credential_policy = ?, updated_at = ? WHERE id = ?")
        .bind(kind)
        .bind(crate::db::now_epoch())
        .bind(id)
        .execute(executor)
        .await?;
    Ok(())
}

/// 更新(FERRUM_V1 D3):slug/protocols/user_agent/is_active 可变。
pub async fn update<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    id: i64,
    slug: &str,
    user_agent: &str,
    is_active: bool,
    protocols: &str,
) -> Result<Option<ChannelRow>, sqlx::Error> {
    sqlx::query_as::<_, ChannelRow>(
        "UPDATE channels SET slug = ?, user_agent = ?, is_active = ?, protocols = ?, \
         updated_at = ? WHERE id = ? RETURNING *, 1 AS tls_verify",
    )
    .bind(slug)
    .bind(user_agent)
    .bind(crate::db::b2i(is_active))
    .bind(protocols)
    .bind(crate::db::now_epoch())
    .bind(id)
    .fetch_optional(executor)
    .await
}

/// 批量启停(批量端点用;行数受 ids≤100 约束)。
pub async fn set_active(
    pool: &sqlx::SqlitePool,
    id: i64,
    is_active: bool,
) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query("UPDATE channels SET is_active = ?, updated_at = ? WHERE id = ?")
            .bind(crate::db::b2i(is_active))
            .bind(crate::db::now_epoch())
            .bind(id)
            .execute(pool)
            .await?
            .rows_affected(),
    )
}

pub async fn delete(pool: &sqlx::SqlitePool, id: i64) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM channels WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected())
}

/// CREST_V1 D2:提供商无限制级联删除(单事务链)。
#[derive(Debug, Clone, Serialize, Default)]
pub struct ChannelCascadeReport {
    pub deleted_physical_models: i64,
    pub deleted_routes: u64,
    pub affected_virtual_models: Vec<super::physical_models::CascadeVirtualModel>,
}

/// 删除前把历史行的渠道/凭据快照补成事实。分块事务执行：删除路径不再在一个
/// 事务里扫写全历史（WAL 单写者下会阻塞前台写超过 busy_timeout）。
async fn backfill_channel_snapshots(pool: &sqlx::SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    const CHUNK: i64 = 5_000;
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let n = sqlx::query(
            "UPDATE call_logs SET channel_slug_snapshot = \
             (SELECT slug FROM channels WHERE id = ?1) \
             WHERE id IN (SELECT id FROM call_logs \
                          WHERE channel_id = ?2 AND channel_slug_snapshot IS NULL LIMIT ?3)",
        )
        .bind(id)
        .bind(id)
        .bind(CHUNK)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        if n == 0 {
            break;
        }
        tokio::task::yield_now().await;
    }
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let n = sqlx::query(
            "UPDATE call_logs SET credential_label_snapshot = \
             (SELECT label FROM channel_credentials WHERE id = call_logs.credential_id) \
             WHERE id IN (SELECT id FROM call_logs \
                          WHERE channel_id = ?1 AND credential_id IS NOT NULL \
                            AND credential_label_snapshot IS NULL LIMIT ?2)",
        )
        .bind(id)
        .bind(CHUNK)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        if n == 0 {
            break;
        }
        tokio::task::yield_now().await;
    }
    Ok(())
}

pub async fn delete_cascade(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<(bool, ChannelCascadeReport), sqlx::Error> {
    let models = super::physical_models::list_for_channel(pool, id).await?;
    for m in &models {
        super::physical_models::backfill_model_name_snapshot(pool, m.id).await?;
    }
    backfill_channel_snapshots(pool, id).await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut report = ChannelCascadeReport::default();
    for m in &models {
        let (found, cascade) = super::physical_models::delete_cascade_tx(&mut tx, m.id).await?;
        if found {
            report.deleted_physical_models += 1;
            report.deleted_routes += cascade.deleted_routes;
            report
                .affected_virtual_models
                .extend(cascade.affected_virtual_models);
        }
    }
    report.affected_virtual_models.sort_by_key(|v| v.id);
    report.affected_virtual_models.dedup_by(|a, b| a.id == b.id);
    let owners = super::provider_credentials::channel_owners(&mut *tx, id, None).await?;
    let deleted = sqlx::query("DELETE FROM channels WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if deleted == 0 {
        tx.rollback().await?;
        return Ok((false, ChannelCascadeReport::default()));
    }
    // CURIUM D5(CU-12):归因同步并入删除事务 —— 渠道 + 级联物理模型一并并 0
    // 哨兵;提交后另起事务的旧形态留崩溃窗(detail 已删而 rollup 仍带键)。
    hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
        &mut tx,
        hermes_router_usage_sqlite::call_logs::UnbindDim::Channel,
        id,
    )
    .await?;
    for m in &models {
        hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
            &mut tx,
            hermes_router_usage_sqlite::call_logs::UnbindDim::PhysicalModel,
            m.id,
        )
        .await?;
    }
    tx.commit().await?;
    super::provider_credentials::notify_owners(pool, owners);
    Ok((true, report))
}

/// CREST_V1 D2:渠道级联预检(确认 Dialog 数据源,只读零副作用)。
pub async fn preview_cascade(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<ChannelCascadeReport, sqlx::Error> {
    let models = super::physical_models::list_for_channel(pool, channel_id).await?;
    let mut report = ChannelCascadeReport {
        deleted_physical_models: models.len() as i64,
        ..Default::default()
    };
    for m in &models {
        report.deleted_routes +=
            super::route_targets::count_routes_for_physical(pool, m.id).await?;
        report
            .affected_virtual_models
            .extend(super::physical_models::cascade_targets(pool, m.id).await?);
    }
    report.affected_virtual_models.sort_by_key(|v| v.id);
    report.affected_virtual_models.dedup_by(|a, b| a.id == b.id);
    Ok(report)
}

/// 分页窗口(AURUM_V1 D10;R8 名称序在分页下保持)。
pub async fn list_paged(
    pool: &sqlx::SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ChannelRow>, i64), sqlx::Error> {
    let f = hermes_core_data::Filter::new();
    let page = hermes_router_db::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: "SELECT COUNT(*) FROM channels",
            list_sql: &format!("{CHANNEL_SELECT} ORDER BY c.slug COLLATE NOCASE, c.id"),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

/// slug 是否已被占用(唯一性仍由 UNIQUE 索引兜底)。
pub async fn slug_exists(pool: &sqlx::SqlitePool, slug: &str) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM channels WHERE slug = ?")
            .bind(slug)
            .fetch_one(pool)
            .await?
            > 0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_matches_contract() {
        assert_eq!(slugify("Agnes"), "agnes");
        assert_eq!(slugify("Agnes Inc"), "agnes-inc");
        assert_eq!(slugify("my_test.provider"), "my-test-provider");
        assert_eq!(slugify("  --OpenAI  v2--  "), "openai-v2");
        assert_eq!(slugify("阿格尼斯"), "", "纯中文折叠为空,由调用方回退");
        assert_eq!(slugify("A"), "a");
        let long = slugify("a".repeat(40).as_str());
        assert_eq!(long.len(), 32);
    }

    #[test]
    fn slug_validation_matches_contract() {
        assert!(is_valid_slug("agnes"));
        assert!(is_valid_slug("agnes-2"));
        assert!(is_valid_slug("a1"));
        assert!(!is_valid_slug("a"), "单字符不足 2 位");
        assert!(!is_valid_slug("Agnes"), "必须全小写");
        assert!(
            is_valid_slug("9yyy"),
            "INDIUM C-4:数字开头合法(与 slugify 一致)"
        );
        assert!(!is_valid_slug("a".repeat(33).as_str()), "超长");
        assert!(!is_valid_slug("-abc"), "不得以 '-' 开头");
        assert!(!is_valid_slug("abc-"), "不得以 '-' 结尾");
    }

    #[tokio::test]
    async fn slug_is_mutable_with_uniqueness() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let owner = crate::tests_support::seed_user(&pool).await;
        let ch = create(&pool, "ch-a", &owner, "", true, "[\"openai-completions\"]")
            .await
            .unwrap();
        assert_eq!(ch.protocols_set(), vec!["openai-completions".to_string()]);
        let renamed = update(&pool, ch.id, "ch-a-renamed", "", true, "[]")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(renamed.slug, "ch-a-renamed");
        let dup = create(&pool, "ch-a-renamed", &owner, "", true, "[]").await;
        assert!(
            matches!(dup, Err(sqlx::Error::Database(_))),
            "slug 唯一冲突必须报错"
        );
        assert!(slug_exists(&pool, "ch-a-renamed").await.unwrap());
        assert!(!slug_exists(&pool, "ch-a-renamed-2").await.unwrap());
    }
}
