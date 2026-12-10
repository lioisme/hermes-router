//! 统计域 settings 键属主面(NEODYMIUM_V1 ADR-ND-2:口径门面的两个上限键
//! 随 UsageSpec 迁址本 crate;键名常量 + 域边界 + 读取器单源在此,网关
//! `db::settings` 以 re-export 维持既有调用路径 —— V8「无孤儿变量」四端
//! 对等不破:键名/域仍由同一份常量承载)。
//!
//! 读取语义与宿主 `bounded_int_setting` 同构:缺行/损坏/越界回内置缺省
//! (fail-open 呈现上限,不阻断查询;OBSIDIAN_V1 D5 的「预置行缺失可见性」
//! 纪律不适用于这两枚呈现上限 —— 它们不是配置正确性事实)。

use sqlx::SqlitePool;

/// `group_by` 分组汇总返回组数上限;域 20..=2000。
pub const KEY_GROUP_SUMMARY_LIMIT: &str = "group_summary_limit";
pub const GROUP_SUMMARY_LIMIT_DEFAULT: i64 = 200;
pub const GROUP_SUMMARY_LIMIT_MIN: i64 = 20;
pub const GROUP_SUMMARY_LIMIT_MAX: i64 = 2000;

/// 汇总 `by_model` 返回模型数上限;域 10..=500。
pub const KEY_BY_MODEL_LIMIT: &str = "by_model_limit";
pub const BY_MODEL_LIMIT_DEFAULT: i64 = 50;
pub const BY_MODEL_LIMIT_MIN: i64 = 10;
pub const BY_MODEL_LIMIT_MAX: i64 = 500;

async fn get(pool: &SqlitePool, key: &str) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM system_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.0))
}

async fn bounded_int_setting(
    pool: &SqlitePool,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, sqlx::Error> {
    let raw = get(pool, key).await?.unwrap_or_default();
    let v: i64 = raw.trim().parse().unwrap_or(default);
    Ok(if (min..=max).contains(&v) { v } else { default })
}

/// 分组汇总组数上限(D6.1 单源,每请求读库即时生效;越界/损坏回内置缺省 200)。
pub async fn group_summary_limit(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_GROUP_SUMMARY_LIMIT,
        GROUP_SUMMARY_LIMIT_DEFAULT,
        GROUP_SUMMARY_LIMIT_MIN,
        GROUP_SUMMARY_LIMIT_MAX,
    )
    .await
}

/// `by_model` top-N 上限(D6.1 单源,每请求读库即时生效;越界/损坏回内置缺省 50)。
pub async fn by_model_limit(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_BY_MODEL_LIMIT,
        BY_MODEL_LIMIT_DEFAULT,
        BY_MODEL_LIMIT_MIN,
        BY_MODEL_LIMIT_MAX,
    )
    .await
}
