//! HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-009/V-010/V-015):错误契约登记簿的**读取与治理面**。
//!
//! 表 = 迁移 088 `error_registry`(种子由代码面派生,复核件
//! `scripts/validation/error_registry_parity.mjs` 两输入互证)。本模块只做三件事:
//!
//! 1. [`ErrorRegistry::load`] —— 全量装载**生效行**为热快照(管理写后热重建,
//!    与 settings / 发送池 / OAuth 注册表同范式 ⇒ 热路径零逐请求回源);
//! 2. [`list`] —— 管理端列表(含未生效行;治理面要看得见全貌);
//! 3. [`update`] —— 管理端单码改写(文案模板 / 允许责任域集合 / 上游透传位 / 启停)。
//!
//! **边界**(与登记簿文件头一致):本表**不存主责域**。主责域的唯一事实源是
//! `GatewayError::error_source()`(逐实例判定);本表只存**允许出现的域集合**,
//! 运行期据此校验「实际归域 ∉ 允许集合」的越界组合(AC-16)。

use std::collections::HashMap;

use sqlx::{Row, SqlitePool};

/// 一枚码的登记行(全列;治理面直出)。
#[derive(Debug, Clone, serde::Serialize)]
pub struct ErrorRegistryRow {
    pub code: String,
    /// `None` = 状态随上游应答动态决定(驱动侧 OAuth 面)
    pub http_status: Option<i64>,
    /// 同码其它状态(逗号分隔原文;`None` = 单状态)
    pub http_status_alts: Option<String>,
    /// 允许责任域集合(逗号分隔;闭集 = `error.rs::ERROR_SOURCES`)
    pub allowed_sources: String,
    /// 文案模板(`None` = 沿用既有渲染轨)
    pub message_template: Option<String>,
    /// **历史列**(客户端透传位):令⑨ 起 `IntoResponse` 恒发网关信封 ⇒ 本列对
    /// 客户端零作用,只保留为登记簿历史事实(写面已随令退役)。
    pub passthrough_upstream: i64,
    /// 保护性拒绝(平台自保生效,非平台故障)
    pub is_protection: i64,
    pub is_active: i64,
    /// 派生来源(ctor / status_code / helper / field / dynamic;可复核)
    pub derivation: String,
    /// 代码面调用点计数(观测面)
    pub sites: i64,
}

impl ErrorRegistryRow {
    /// 允许责任域集合(切分单点;空串 = 空集,由判据件保证不发生)。
    pub fn allowed(&self) -> Vec<&str> {
        self.allowed_sources
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// 该码是否允许出现在这个主责域下(AC-16 的判据核心)。
    pub fn allows_source(&self, source: &str) -> bool {
        self.allowed().contains(&source)
    }
}

/// 生效行热快照(码 → 登记行)。
#[derive(Debug, Default)]
pub struct ErrorRegistry {
    rows: HashMap<String, ErrorRegistryRow>,
}

impl ErrorRegistry {
    /// 全量装载**生效行**(`is_active = 1`)。读失败由调用方 fail-open 处理
    /// (空表 = 零登记 ⇒ 零越界判定,不阻断推理)。
    pub async fn load(pool: &SqlitePool) -> Result<Self, sqlx::Error> {
        let rows = sqlx::query("SELECT * FROM error_registry WHERE is_active = 1")
            .fetch_all(pool)
            .await?;
        Ok(Self {
            rows: rows
                .iter()
                .map(map_row)
                .map(|r| (r.code.clone(), r))
                .collect(),
        })
    }

    pub fn get(&self, code: &str) -> Option<&ErrorRegistryRow> {
        self.rows.get(code)
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// 越界判定单点:`None` = 该码未登记(fail-open,不判越界)。
    pub fn source_violation(&self, code: &str, source: &str) -> Option<(&ErrorRegistryRow, bool)> {
        self.get(code).map(|r| (r, !r.allows_source(source)))
    }
}

fn map_row(r: &sqlx::sqlite::SqliteRow) -> ErrorRegistryRow {
    ErrorRegistryRow {
        code: r.get("code"),
        http_status: r.get("http_status"),
        http_status_alts: r.get("http_status_alts"),
        allowed_sources: r.get("allowed_sources"),
        message_template: r.get("message_template"),
        passthrough_upstream: r.get("passthrough_upstream"),
        is_protection: r.get("is_protection"),
        is_active: r.get("is_active"),
        derivation: r.get("derivation"),
        sites: r.get("sites"),
    }
}

/// 该码是否为**在册生效码**(HYDRARGYUM_V1 D6d:归因规则的归一目标必须闭集在册)。
pub async fn is_active_code(pool: &SqlitePool, code: &str) -> Result<bool, sqlx::Error> {
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM error_registry WHERE code = ? AND is_active = 1")
            .bind(code)
            .fetch_one(pool)
            .await?;
    Ok(n > 0)
}

/// 管理端列表(含未生效行;稳定序 = 码字典序)。
pub async fn list(pool: &SqlitePool) -> Result<Vec<ErrorRegistryRow>, sqlx::Error> {
    let rows = sqlx::query("SELECT * FROM error_registry ORDER BY code")
        .fetch_all(pool)
        .await?;
    Ok(rows.iter().map(map_row).collect())
}

/// 管理端单码改写。`None` = 该字段不改(局部更新;空串文案 = 清空模板回落既有渲染轨)。
///
/// 返回 `false` = 码不存在(未知码不许「写进空气里」,调用方 404)。
/// `allowed_sources` 的**闭集校验**在 API 层做(平台 crate 零 error.rs 依赖面,
/// 闭集常量属主 = `hermes_router_platform::error::GatewayError::ERROR_SOURCES`)。
pub async fn update(
    pool: &SqlitePool,
    code: &str,
    message_template: Option<Option<&str>>,
    allowed_sources: Option<&str>,
    is_active: Option<bool>,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM error_registry WHERE code = ?")
        .bind(code)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        tx.rollback().await?;
        return Ok(false);
    }
    if let Some(tpl) = message_template {
        sqlx::query("UPDATE error_registry SET message_template = ? WHERE code = ?")
            .bind(tpl)
            .bind(code)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(srcs) = allowed_sources {
        sqlx::query("UPDATE error_registry SET allowed_sources = ? WHERE code = ?")
            .bind(srcs)
            .bind(code)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(v) = is_active {
        sqlx::query("UPDATE error_registry SET is_active = ? WHERE code = ?")
            .bind(i64::from(v))
            .bind(code)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}
