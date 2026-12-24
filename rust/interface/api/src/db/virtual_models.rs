//! virtual_models / virtual_model_routes 仓储(BP §4)。
//! 虚拟模型独立于驱动与套餐存在,可被多个套餐引用,可路由到多个物理模型。
//! RECTIFY_V1 D2:价格为平台模型属性(迁移 009),计费唯一来源。
//! RECTIFY_V2 D1:0 = 免费(无"未定价"状态;读取路径 COALESCE(price,0) 兜底)。
//! CALIBER_V1 D2/D3:计价口径 USD/1M 三价(input/output/cache;按张计价列退役 = 020);
//! D4 模态显式声明经 VERTEX_V1 D1 整体退役(031)—— 网关不感知模型能力(V9)。

//! NOVA_V1 D4:`protocol` 单值列退役(025)—— 协议集 = 提供商有效集运行时派生。
//! APOGEE_V1 D3.2(整数轨道,不变量 V3):三价列 = **micro-USD / 1M tokens**
//! 整数(030);**COBALT_V1 D12(V352) 起计价单轨化** —— 倍率与「原价」第二轨已物理退役;
//! USD 十进制仅存在于 API 边界(端点层 `money::usd_to_micros` /
//! `billing::permille_to_usd` 换算,序列化边界除回)。

use serde::Serialize;
use sqlx::FromRow;

use hermes_core_data::TimeStamp;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct VirtualModelRow {
    pub id: i64,
    pub name: String,
    pub description: String,
    /// 平台定价(micro-USD / 1M tokens;030 整数轨道;0 = 免费)
    pub input_price: i64,
    pub output_price: i64,
    /// 缓存命中单价(micro-USD / 1M;0 = 缓存命中免费)
    #[sqlx(default)]
    pub cache_price: i64,
    /// PLATINUM_V2 D3:缓存写入单价(micro-USD/1M;0 = 回落输入价)
    #[sqlx(default)]
    pub cache_write_price: i64,
    /// ── COBALT_V1 D14(V355,069 列):档位(普通/测试/免费)──
    /// `normal` 无后缀 / `test` 仅测试人员可调(名补 `:test`)/ `free`(名补 `:free`)。
    /// ROENTGENIUM TG07:类型与价格解耦 —— 免费最终价由售出倍率实现(缺省 0,
    /// free 档倍率仅 0),基准价可自由设置;档位派生 payer 与可见性,不改写价格。
    #[sqlx(default)]
    pub model_tier: String,
    /// DYZPROSIUM_V1 D2（令②）：发布锚 —— 发布者用户（NULL = 管理员代建/存量行）。
    #[sqlx(default)]
    pub publisher_user_id: Option<String>,
    /// ── COBALT_V1 D12(V352,070 列):原价同步锁 ──
    /// 1 = 同步不覆写本行三价(管理员手工锁;取代旧原价锁定位)
    #[sqlx(default)]
    pub price_sync_locked: i64,
    /// ── 15D D02(074 列):计价模式 ──
    /// `per_token`(缺省,按量三价)/ `per_request`(按次单价恒算,Token 仅观测)。
    /// 未知值 fail-open 归 per_token(CHECK 保证闭集;兜底宁可不超额计费)。
    #[sqlx(default)]
    pub pricing_mode: String,
    /// ── 15D D02(074 列):按次单价(micro-USD / call;0 = 免费按次)──
    #[sqlx(default)]
    pub price_per_request_micros: i64,
    /// ── OGANESSON_V1 T3.1:路由策略(策略是使用方的属性)──
    /// `ordered`(缺省,按分流位置依次)| `weighted`(priority 分层 + 权重);
    /// 词表单源 = `hermes_core_routing::policy::ROUTE_POLICY_KINDS`。
    #[sqlx(default)]
    pub routing_policy: String,
    /// PLUTONIUM_V1 D4：上下文窗口（备注，不参与路由/校验/计费）。
    #[sqlx(default)]
    pub context_window: Option<i64>,
    /// PLUTONIUM_V1 D4：最大输出（备注，不参与路由/校验/计费）。
    #[sqlx(default)]
    pub max_output_tokens: Option<i64>,
    /// WO-164 令④⑤:同步模态(JSON 数组字符串;NULL = 未知)与自由标签(JSON 数组)。
    #[sqlx(default)]
    pub input_modalities: Option<String>,
    #[sqlx(default)]
    pub output_modalities: Option<String>,
    #[sqlx(default)]
    pub tags: String,
    /// 显式厂商键(空 = 回落 `vendor_registry::classify_with_name`)。
    #[sqlx(default)]
    pub vendor_key: Option<String>,
    /// WO-164 令④:1 = 元数据同步不覆写本行(管理员手工锁)。
    #[sqlx(default)]
    pub metadata_sync_locked: i64,
    #[sqlx(default)]
    pub metadata_synced_at: Option<i64>,
    /// ── LAWRENCIUM_V1 D5(令⑧):收购/出售双倍率(整数 ppm;1_000_000 = 1.0×)──
    /// 基准价 = 上方五价;有效售价/有效收购价 = 基准 × 对应倍率。
    /// DB CHECK 保证 `purchase_multiplier_ppm ≤ sale_multiplier_ppm`。
    #[sqlx(default)]
    pub sale_multiplier_ppm: i64,
    #[sqlx(default)]
    pub purchase_multiplier_ppm: i64,
    /// LAWRENCIUM_V1 D8(令⑪):当前价格版本行(price_versions;调用冻结引用)。
    #[sqlx(default)]
    pub price_version_id: Option<i64>,
    pub is_active: i64,
    pub created_at: TimeStamp,
}

impl VirtualModelRow {
    /// 有效计价快照(计费唯一入口消费;D3.1 类型直通 = 接缝 **J-7**,ARCHITECTURE §8.5;TERRA_V1 D4)
    ///
    /// 15D D02:双计价随快照出 —— 模式未知值 fail-open 归 `per_token`
    /// (CHECK 保证闭集;兜底宁可走三价公式也不白送按次费)。
    pub fn billing_rates(&self) -> hermes_router_commerce::billing::BillingRates {
        use hermes_router_commerce::billing::PricingMode;
        hermes_router_commerce::billing::BillingRates {
            input_per_mtok: self.input_price,
            output_per_mtok: self.output_price,
            cache_per_mtok: self.cache_price,
            cache_write_per_mtok: self.cache_write_price,
            pricing_mode: PricingMode::parse(&self.pricing_mode).unwrap_or(PricingMode::PerToken),
            price_per_request_micros: self.price_per_request_micros,
        }
    }

    /// LAWRENCIUM_V1 D5(令⑧):价格书快照(基准价 + 双倍率)。
    /// 生产调用点唯一消费入口;结算金额只经 `commerce::billing::quote_micros`。
    pub fn price_book(&self) -> hermes_router_commerce::billing::PriceBook {
        hermes_router_commerce::billing::PriceBook {
            base: self.billing_rates(),
            sale_multiplier_ppm: self.sale_multiplier_ppm,
            purchase_multiplier_ppm: self.purchase_multiplier_ppm,
        }
    }

    /// 展示用有效售价费率(目录/管理面;结算不走本函数)。
    pub fn effective_sale_rates(&self) -> hermes_router_commerce::billing::BillingRates {
        self.price_book().effective_sale_rates()
    }

    /// 展示用有效收购费率(管理面/生产者条款;结算不走本函数)。
    pub fn effective_purchase_rates(&self) -> hermes_router_commerce::billing::BillingRates {
        self.price_book().effective_purchase_rates()
    }
}

/// ── COBALT_V1 D14(V355):平台模型三档闭集 ──────────────────────────────────
/// 普通(`normal`)/ 测试(`test`,仅测试人员可调)/ 免费(`free`,价格恒 0)。
pub const MODEL_TIERS: [&str; 3] = ["normal", "test", "free"];

pub fn is_valid_tier(s: &str) -> bool {
    MODEL_TIERS.contains(&s)
}

/// 档位 → 名后缀(`normal` = 无后缀;单源)。
pub fn tier_suffix(tier: &str) -> Option<&'static str> {
    match tier {
        "test" => Some(":test"),
        "free" => Some(":free"),
        _ => None,
    }
}

/// 剥离既有档位后缀(先剥后补;**单源**,写路径与校验共用)。
pub fn strip_tier_suffix(name: &str) -> &str {
    let n = name.trim();
    for s in [":test", ":free"] {
        if let Some(stripped) = n.strip_suffix(s) {
            return stripped;
        }
    }
    n
}

/// 档位名归一(写路径唯一入口):先剥任何既有档位后缀,再按 `tier` 补后缀。
/// `normal` ⇒ 裸名;`test` ⇒ `:test`;`free` ⇒ `:free`。切档即改名(文档化)。
pub fn normalize_tier_name(name: &str, tier: &str) -> String {
    let base = strip_tier_suffix(name);
    match tier_suffix(tier) {
        Some(s) => format!("{base}{s}"),
        None => base.to_string(),
    }
}

/// 显式列面(CURIUM D8 / CU-20):`SELECT *` 退役 —— 新列必须显式入列
/// (列表面即漂移守卫;原「drift-guard 注释 + sqlx(default) 兜底」双保险
/// 收敛为单一看得见的列面)。
const VIRTUAL_MODEL_COLS: &str = "id, name, description, routing_policy, is_active, created_at, input_price, output_price, cache_price, model_tier, price_sync_locked, pricing_mode, price_per_request_micros, context_window, max_output_tokens, cache_write_price, price_source, price_source_ref, price_synced_at, publisher_user_id, sale_multiplier_ppm, purchase_multiplier_ppm, price_version_id, input_modalities, output_modalities, tags, vendor_key, metadata_sync_locked, metadata_synced_at";

pub async fn list(pool: &sqlx::SqlitePool) -> Result<Vec<VirtualModelRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {VIRTUAL_MODEL_COLS} FROM virtual_models ORDER BY name COLLATE NOCASE, id"
    ))
    .fetch_all(pool)
    .await
}

pub async fn find_by_id(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<Option<VirtualModelRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {VIRTUAL_MODEL_COLS} FROM virtual_models WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 按名称精确查找(FULL_V1 G-4:admin usage logs 的 virtual_model 筛选)。
pub async fn find_by_name(
    pool: &sqlx::SqlitePool,
    name: &str,
) -> Result<Option<VirtualModelRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM virtual_models WHERE name = ?")
        .bind(name)
        .fetch_optional(pool)
        .await
}

#[allow(clippy::too_many_arguments)]
pub async fn create(
    pool: &sqlx::SqlitePool,
    name: &str,
    description: &str,
    input_price: i64,
    output_price: i64,
    cache_price: i64,
    model_tier: &str,
    is_active: bool,
) -> Result<VirtualModelRow, sqlx::Error> {
    let spec = VirtualModelInsert {
        name,
        description,
        input_price,
        output_price,
        cache_price,
        model_tier,
        is_active,
        publisher_user_id: None,
    };
    create_with_publisher(pool, &spec).await
}

/// DYZPROSIUM_V1 D2（令②）：发布通路的写路径参数束（`VirtualModelInsert`）。
pub struct VirtualModelInsert<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub input_price: i64,
    pub output_price: i64,
    pub cache_price: i64,
    pub model_tier: &'a str,
    pub is_active: bool,
    /// 发布者用户（令② 锚点）；`None` = 管理员代建/存量语义（列可空，行为零变化）。
    pub publisher_user_id: Option<&'a str>,
}

/// 发布通路的写路径单源（pool 版；`publisher_user_id = None` = 存量语义）。
pub async fn create_with_publisher(
    pool: &sqlx::SqlitePool,
    spec: &VirtualModelInsert<'_>,
) -> Result<VirtualModelRow, sqlx::Error> {
    insert_with_publisher(pool, spec).await
}

/// 事务执行器版（发布通路的单事务写：模型行 + 分流腿同回滚域）。
pub async fn insert_with_publisher(
    exec: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    spec: &VirtualModelInsert<'_>,
) -> Result<VirtualModelRow, sqlx::Error> {
    // 列集 = 全表列(001 + 030/047/069/070/074/094 增列 + 099 publisher):
    // 缺列 = SELECT * 列数漂移「N values for M columns」(本地旧库 vs 全量迁移链形态差异)。
    // FERRUM_V1 D5:`max_concurrency`/`multiplier_permille` 随限额域退役(101 迁移)。
    sqlx::query_as::<_, VirtualModelRow>(
        "INSERT INTO virtual_models (name, description, \
         input_price, output_price, cache_price, cache_write_price, \
         model_tier, price_sync_locked, pricing_mode, \
         price_per_request_micros, routing_policy, \
         context_window, max_output_tokens, is_active, publisher_user_id, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         RETURNING *",
    )
    .bind(spec.name)
    .bind(spec.description)
    .bind(spec.input_price)
    .bind(spec.output_price)
    .bind(spec.cache_price)
    .bind(0i64)
    .bind(spec.model_tier)
    .bind(0i64)
    .bind("per_token")
    .bind(0i64)
    .bind("ordered")
    .bind(Option::<i64>::None)
    .bind(Option::<i64>::None)
    .bind(i64::from(spec.is_active))
    .bind(spec.publisher_user_id)
    .bind(TimeStamp::now())
    .fetch_one(exec)
    .await
}

/// WO-164 令⑤:平台模型自由标签(JSON 数组单源;校验在 API 层)。
pub async fn set_tags(
    pool: &sqlx::SqlitePool,
    id: i64,
    tags_json: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE virtual_models SET tags = ? WHERE id = ?")
        .bind(tags_json)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// WO-164 令④:元数据同步锁(1 = 不覆写本行)。
pub async fn set_metadata_lock(
    pool: &sqlx::SqlitePool,
    id: i64,
    locked: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE virtual_models SET metadata_sync_locked = ? WHERE id = ?")
        .bind(i64::from(locked))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 手工模态声明(平台模型编辑页;同步锁不碰)。
pub async fn set_modalities(
    pool: &sqlx::SqlitePool,
    id: i64,
    input_modalities: Option<&str>,
    output_modalities: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE virtual_models SET \
            input_modalities = COALESCE(?, input_modalities), \
            output_modalities = COALESCE(?, output_modalities) \
         WHERE id = ?",
    )
    .bind(input_modalities)
    .bind(output_modalities)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 显式厂商键(空串 = 清空 ⇒ 回落按名派生)。
pub async fn set_vendor_key(
    pool: &sqlx::SqlitePool,
    id: i64,
    vendor_key: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE virtual_models SET vendor_key = ? WHERE id = ?")
        .bind(vendor_key.filter(|k| !k.trim().is_empty()))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// WO-164 令④:元数据同步写入单点(上下文/最大输出/模态/厂商;锁与价格列不碰)。
#[allow(clippy::too_many_arguments)]
pub async fn apply_metadata(
    pool: &sqlx::SqlitePool,
    id: i64,
    context_window: Option<i64>,
    max_output_tokens: Option<i64>,
    input_modalities: Option<&str>,
    output_modalities: Option<&str>,
    vendor_key: Option<&str>,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE virtual_models SET \
            context_window = COALESCE(?, context_window), \
            max_output_tokens = COALESCE(?, max_output_tokens), \
            input_modalities = COALESCE(?, input_modalities), \
            output_modalities = COALESCE(?, output_modalities), \
            vendor_key = COALESCE(?, vendor_key), \
            metadata_synced_at = ? \
         WHERE id = ?",
    )
    .bind(context_window)
    .bind(max_output_tokens)
    .bind(input_modalities)
    .bind(output_modalities)
    .bind(vendor_key.filter(|k| !k.trim().is_empty()))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 15D D02:计价模式 + 按次单价落库(per_request 模式的三价仅为观测留存;
/// `pricing_mode` 下标到闭集,非法值 400 由写路径前置校验)。
pub async fn set_pricing(
    pool: &sqlx::SqlitePool,
    id: i64,
    pricing_mode: &str,
    price_per_request_micros: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE virtual_models SET pricing_mode = ?, price_per_request_micros = ? WHERE id = ?",
    )
    .bind(pricing_mode)
    .bind(price_per_request_micros)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// LAWRENCIUM_V1 D5(令⑧):收购/出售双倍率落库(唯一写路径;
/// `purchase ≤ sale` 的域校验在 API 层写入口 + DB CHECK 双重保证 —— 本层只做仓储)。
pub async fn set_multipliers(
    pool: &sqlx::SqlitePool,
    id: i64,
    sale_multiplier_ppm: i64,
    purchase_multiplier_ppm: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE virtual_models SET sale_multiplier_ppm = ?, purchase_multiplier_ppm = ? \
         WHERE id = ?",
    )
    .bind(sale_multiplier_ppm)
    .bind(purchase_multiplier_ppm)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// PLUTONIUM_V1 D4：平台模型上下文/最大输出（仅备注）。
/// `None` = 保留原值（PATCH 语义）；写入域校验在 API 层。
/// FERRUM_V1 D5：`multiplier_permille` 随订阅倍率域退役（101 迁移）。
pub async fn set_marketplace_meta(
    pool: &sqlx::SqlitePool,
    id: i64,
    context_window: Option<i64>,
    max_output_tokens: Option<i64>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE virtual_models SET \
            context_window = COALESCE(?, context_window), \
            max_output_tokens = COALESCE(?, max_output_tokens) \
         WHERE id = ?",
    )
    .bind(context_window)
    .bind(max_output_tokens)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// OGANESSON_V1 T3.1:路由策略落列(两值闭集;DB CHECK 兜底,写入口校验在 API 层)。
pub async fn set_routing_policy(
    pool: &sqlx::SqlitePool,
    id: i64,
    kind: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE virtual_models SET routing_policy = ? WHERE id = ?")
        .bind(kind)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// RECTIFY_V1 D4:平台模型名可改(锚点为内部 id;唯一性由调用方映射 409)。
#[allow(clippy::too_many_arguments)]
pub async fn update(
    pool: &sqlx::SqlitePool,
    id: i64,
    name: &str,
    description: &str,
    input_price: i64,
    output_price: i64,
    cache_price: i64,
    model_tier: &str,
    is_active: bool,
) -> Result<Option<VirtualModelRow>, sqlx::Error> {
    sqlx::query_as::<_, VirtualModelRow>(
        "UPDATE virtual_models SET name = ?, description = ?, \
         input_price = ?, output_price = ?, cache_price = ?, model_tier = ?, \
         is_active = ? WHERE id = ? RETURNING *",
    )
    .bind(name)
    .bind(description)
    .bind(input_price)
    .bind(output_price)
    .bind(cache_price)
    .bind(model_tier)
    .bind(i64::from(is_active))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// COBALT_V1 D12(V352):原价同步锁写(1 = 同步不覆写本行三价)。
/// 取代旧原价锁定位写(随「原价」概念退役;070 列 `price_sync_locked`)。
pub async fn set_price_sync_locked(
    pool: &sqlx::SqlitePool,
    id: i64,
    locked: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE virtual_models SET price_sync_locked = ? WHERE id = ?")
        .bind(i64::from(locked))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 同步/批量启停专用:只翻转 is_active。
pub async fn set_active(
    pool: &sqlx::SqlitePool,
    id: i64,
    is_active: bool,
) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query("UPDATE virtual_models SET is_active = ? WHERE id = ?")
            .bind(i64::from(is_active))
            .bind(id)
            .execute(pool)
            .await?
            .rows_affected(),
    )
}

pub async fn delete(pool: &sqlx::SqlitePool, id: i64) -> Result<u64, sqlx::Error> {
    // RECTIFY_V1 D1:平台模型物理可删 —— call_logs.virtual_model_id ON DELETE
    // SET NULL(011)承接日志引用;日志行零丢失(行保留)。
    // (旧计划挂靠表 plan_virtual_models 已随订阅退役于迁移 101 DROP,级联解绑语义不复存在)
    // CURIUM D5(CU-12):删除与归因同步并入同一事务(提交后另起事务留崩溃窗)。
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // 令⑩:平台模型删除前把模型名快照进历史行(删除后 JOIN 归 None)。
    sqlx::query(
        "UPDATE call_logs SET vm_name_snapshot = \
         COALESCE(vm_name_snapshot, (SELECT name FROM virtual_models WHERE id = ?)) \
         WHERE virtual_model_id = ? AND vm_name_snapshot IS NULL",
    )
    .bind(id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let n = sqlx::query("DELETE FROM virtual_models WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    // APOGEE D1.3 归因同步矩阵:rollup 无 FK,显式并哨兵(V5 恒等)
    hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
        &mut tx,
        hermes_router_usage_sqlite::call_logs::UnbindDim::VirtualModel,
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(n)
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct RouteRow {
    pub id: i64,
    pub virtual_model_id: i64,
    pub physical_model_id: i64,
    pub weight: i64,
    pub priority: i64,
    /// `ordered` 策略的序键(每个平台模型内从 0 起连续;创建即末位)。
    pub position: i64,
    pub is_active: i64,
}

pub async fn list_routes(
    pool: &sqlx::SqlitePool,
    virtual_model_id: i64,
) -> Result<Vec<RouteRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM virtual_model_routes WHERE virtual_model_id = ? \
         ORDER BY position ASC, id ASC",
    )
    .bind(virtual_model_id)
    .fetch_all(pool)
    .await
}

/// 创建路由(Executor 泛型,PRISM_V1 D9:支持「自动建模型 + 建路由」同事务)。
pub async fn create_route(
    exec: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    virtual_model_id: i64,
    physical_model_id: i64,
    weight: i64,
    priority: i64,
    is_active: bool,
) -> Result<RouteRow, sqlx::Error> {
    sqlx::query_as::<_, RouteRow>(
        "INSERT INTO virtual_model_routes \
            (virtual_model_id, physical_model_id, weight, priority, position, is_active) \
         VALUES (?, ?, ?, ?, \
            (SELECT COALESCE(MAX(position), -1) + 1 FROM virtual_model_routes \
             WHERE virtual_model_id = ?), ?) \
         RETURNING *",
    )
    .bind(virtual_model_id)
    .bind(physical_model_id)
    .bind(weight)
    .bind(priority)
    .bind(virtual_model_id)
    .bind(i64::from(is_active))
    .fetch_one(exec)
    .await
}

/// OGANESSON_V1 T3.1:按给定 id 序重排 `ordered` 的尝试顺序(position = 下标)。
/// `ordered` 必须恰好是该平台模型现存的全部路由(含停用位)—— 多、少、混入他模型
/// 的 id 一律 `InvalidOrder`,不写库。
pub async fn reorder_routes(
    pool: &hermes_router_db::Pool,
    virtual_model_id: i64,
    ordered: &[i64],
) -> Result<(), ReorderError> {
    if ordered
        .iter()
        .collect::<std::collections::HashSet<_>>()
        .len()
        != ordered.len()
    {
        return Err(ReorderError::InvalidOrder);
    }
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(ReorderError::Db)?;
    let mut existing: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM virtual_model_routes WHERE virtual_model_id = ?")
            .bind(virtual_model_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(ReorderError::Db)?;
    existing.sort_unstable();
    let mut given = ordered.to_vec();
    given.sort_unstable();
    if given != existing {
        return Err(ReorderError::InvalidOrder);
    }
    for (position, id) in ordered.iter().enumerate() {
        sqlx::query("UPDATE virtual_model_routes SET position = ? WHERE id = ?")
            .bind(position as i64)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(ReorderError::Db)?;
    }
    tx.commit().await.map_err(ReorderError::Db)
}

#[derive(Debug)]
pub enum ReorderError {
    InvalidOrder,
    Db(sqlx::Error),
}

pub async fn delete_route(pool: &sqlx::SqlitePool, id: i64) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let row: Option<i64> =
        sqlx::query_scalar("SELECT virtual_model_id FROM virtual_model_routes WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let n = sqlx::query("DELETE FROM virtual_model_routes WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if let Some(vm_id) = row {
        renumber_positions(&mut *tx, vm_id).await?;
    }
    tx.commit().await?;
    Ok(n)
}

/// 删除路由后把该平台模型的路由按现存顺序重新编号为 0..n(序键保持连续、无空洞;
/// 现存顺序不变,只补空洞)。
pub(crate) async fn renumber_positions(
    exec: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    virtual_model_id: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE virtual_model_routes SET position = (\
            SELECT COUNT(*) FROM virtual_model_routes earlier \
            WHERE earlier.virtual_model_id = virtual_model_routes.virtual_model_id \
              AND (earlier.position, earlier.id) < (virtual_model_routes.position, virtual_model_routes.id)) \
         WHERE virtual_model_id = ?",
    )
    .bind(virtual_model_id)
    .execute(exec)
    .await
    .map(|_| ())
}

/// 批量:本平台模型下现存的路由 id 集(缺项由呈现层逐项报 not found)。
pub async fn existing_route_ids(
    pool: &sqlx::SqlitePool,
    vm_id: i64,
    ids: &[i64],
) -> Result<std::collections::HashSet<i64>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashSet::new());
    }
    let marks = vec!["?"; ids.len()].join(",");
    let sql = format!(
        "SELECT id FROM virtual_model_routes WHERE virtual_model_id = ? AND id IN ({marks})"
    );
    let mut q = sqlx::query_scalar::<_, i64>(&sql).bind(vm_id);
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.fetch_all(pool).await?.into_iter().collect())
}

/// 批量路由启停/删除(集合语句;作用域钉在 vm_id)。删除后序键重编号保持连续。
pub async fn batch_apply_routes(
    pool: &sqlx::SqlitePool,
    vm_id: i64,
    ids: &[i64],
    op: &str,
) -> Result<(), sqlx::Error> {
    if ids.is_empty() {
        return Ok(());
    }
    let marks = vec!["?"; ids.len()].join(",");
    let sql = match op {
        "delete" => format!(
            "DELETE FROM virtual_model_routes WHERE virtual_model_id = ? AND id IN ({marks})"
        ),
        "enable" => format!(
            "UPDATE virtual_model_routes SET is_active = 1 WHERE virtual_model_id = ? AND id IN ({marks})"
        ),
        "disable" => format!(
            "UPDATE virtual_model_routes SET is_active = 0 WHERE virtual_model_id = ? AND id IN ({marks})"
        ),
        _ => return Ok(()),
    };
    let mut q = sqlx::query(&sql).bind(vm_id);
    for id in ids {
        q = q.bind(id);
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    q.execute(&mut *tx).await?;
    if op == "delete" {
        renumber_positions(&mut *tx, vm_id).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// ASTATINE_V1 D3（令③）：同一用户在同一平台模型上**只保留一条腿**。
///
/// `owned_physical_model_ids` 由 API 编排层经上游域仓储取得（C17 围栏：
/// 平台域仓储不得 JOIN `channels`），本函数只做平台域 DELETE。
/// 调用方必须在事务内、且在插入新腿之前调用（否则新腿会被一并删除）。
pub async fn delete_routes_except<'e, E>(
    exec: E,
    virtual_model_id: i64,
    owned_physical_model_ids: &[i64],
    keep_physical_model_id: i64,
) -> Result<u64, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if owned_physical_model_ids.is_empty() {
        return Ok(0);
    }
    let marks = vec!["?"; owned_physical_model_ids.len()].join(",");
    let sql = format!(
        "DELETE FROM virtual_model_routes \
         WHERE virtual_model_id = ? AND physical_model_id <> ? \
           AND physical_model_id IN ({marks})"
    );
    let mut q = sqlx::query(&sql)
        .bind(virtual_model_id)
        .bind(keep_physical_model_id);
    for id in owned_physical_model_ids {
        q = q.bind(id);
    }
    Ok(q.execute(exec).await?.rows_affected())
}

/// 路由编辑(PORTAL_V2 D10):PATCH 语义复用 PUT——仅更新显式提供的字段。
/// RECTIFY_V3 G-V2a:放开 physical_model_id 更换(编辑回显 + 换绑需求),
/// 存在/激活/停用目标等校验由 handler 承担(与 create 同语义)。
#[allow(clippy::too_many_arguments)]
pub async fn update_route(
    pool: &sqlx::SqlitePool,
    id: i64,
    physical_model_id: Option<i64>,
    weight: Option<i64>,
    priority: Option<i64>,
    is_active: Option<bool>,
) -> Result<Option<RouteRow>, sqlx::Error> {
    sqlx::query_as::<_, RouteRow>(
        "UPDATE virtual_model_routes SET \
         physical_model_id = COALESCE(?, physical_model_id), \
         weight = COALESCE(?, weight), \
         priority = COALESCE(?, priority), \
         is_active = COALESCE(?, is_active) \
         WHERE id = ? RETURNING *",
    )
    .bind(physical_model_id)
    .bind(weight)
    .bind(priority)
    .bind(is_active.map(crate::db::b2i))
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn find_route(pool: &sqlx::SqlitePool, id: i64) -> Result<Option<RouteRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM virtual_model_routes WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

// ─── FERRUM_V1 D4（令⑤⑦）：生产者侧对接腿读/查（api::producer 专用）──────────

/// 对接腿行（上游模型维；含平台模型名，出参在 API 层装配）。
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct PhysicalLegRow {
    pub route_id: i64,
    pub virtual_model_id: i64,
    pub virtual_model_name: String,
    pub priority: i64,
    pub weight: i64,
    pub is_active: i64,
}

/// 某上游模型的全部对接腿（平台模型 id/名/启停 + 腿参数）。
pub async fn list_legs_for_physical(
    pool: &sqlx::SqlitePool,
    physical_model_id: i64,
) -> Result<Vec<PhysicalLegRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.id AS route_id, r.virtual_model_id, vm.name AS virtual_model_name, \
         r.priority, r.weight, r.is_active \
         FROM virtual_model_routes r JOIN virtual_models vm ON vm.id = r.virtual_model_id \
         WHERE r.physical_model_id = ? ORDER BY r.priority ASC, r.weight DESC, r.id ASC",
    )
    .bind(physical_model_id)
    .fetch_all(pool)
    .await
}

/// 同上游模型同平台模型已有腿？（409 `binding_exists` 判据）
pub async fn route_exists(
    pool: &sqlx::SqlitePool,
    virtual_model_id: i64,
    physical_model_id: i64,
) -> Result<bool, sqlx::Error> {
    route_exists_in(pool, virtual_model_id, physical_model_id).await
}

/// 同 [`route_exists`]，但吃任意 Executor（**ZINC_V1 D6**：一键对接在事务内判重）。
///
/// 为什么要 tx 形态：批量对接的「全有全无」要求判重与建腿**在同一事务同一快照**里 ——
/// 先用 pool 判重再在 tx 里建腿，两次读之间可能插进第二条（并发一键 = 双写同一条腿，
/// 唯一约束会把它变成 500）。事务内判重把「并发同请求」收敛成 `exists`。
pub async fn route_exists_in<'e, E>(
    exec: E,
    virtual_model_id: i64,
    physical_model_id: i64,
) -> Result<bool, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM virtual_model_routes \
         WHERE virtual_model_id = ? AND physical_model_id = ?",
    )
    .bind(virtual_model_id)
    .bind(physical_model_id)
    .fetch_one(exec)
    .await?
        > 0)
}

/// 解绑前的腿定位（用户侧单腿解绑按「上游模型 × 平台模型」复合锚）。
pub async fn find_route_id(
    pool: &sqlx::SqlitePool,
    virtual_model_id: i64,
    physical_model_id: i64,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM virtual_model_routes \
         WHERE virtual_model_id = ? AND physical_model_id = ? LIMIT 1",
    )
    .bind(virtual_model_id)
    .bind(physical_model_id)
    .fetch_optional(pool)
    .await
}

/// LAWRENCIUM_V1 D8(令⑪):改价即版本 —— 价格书不可变快照。
///
/// 每次 create/update(含倍率/档位/价格)后调用:写入 `price_versions` 新版本行
/// (`price_json` = 完整价格书),并把 `virtual_models.price_version_id` 指向它。
/// 调用侧(结算)把该 id 冻结进 `call_logs.price_version_id` ⇒ 调价后历史可回放。
pub async fn record_price_version(
    pool: &sqlx::SqlitePool,
    id: i64,
    actor: Option<&str>,
    reason: &str,
) -> Result<i64, sqlx::Error> {
    let row = find_by_id(pool, id)
        .await?
        .ok_or_else(|| sqlx::Error::RowNotFound)?;
    let price_json = serde_json::json!({
        "pricing_mode": row.pricing_mode,
        "input_price": row.input_price,
        "output_price": row.output_price,
        "cache_price": row.cache_price,
        "cache_write_price": row.cache_write_price,
        "price_per_request_micros": row.price_per_request_micros,
        "sale_multiplier_ppm": row.sale_multiplier_ppm,
        "purchase_multiplier_ppm": row.purchase_multiplier_ppm,
        "model_tier": row.model_tier,
    })
    .to_string();
    let now = crate::db::now_epoch().epoch();
    let version: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) + 1 FROM price_versions \
         WHERE scope = 'platform_model' AND scope_id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    let vid: i64 = sqlx::query_scalar(
        "INSERT INTO price_versions \
         (scope, scope_id, version, price_json, effective_at, created_by, reason, created_at) \
         VALUES ('platform_model', ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(id)
    .bind(version)
    .bind(&price_json)
    .bind(now)
    .bind(actor)
    .bind(reason)
    .bind(now)
    .fetch_one(pool)
    .await?;
    sqlx::query("UPDATE virtual_models SET price_version_id = ? WHERE id = ?")
        .bind(vid)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(vid)
}

/// LAWRENCIUM_V1 D8(令⑪):活跃路由腿数(可服务判定;SQL 住 db 层,C15 禁 handler 内联)。
pub async fn active_route_count(
    pool: &sqlx::SqlitePool,
    virtual_model_id: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM virtual_model_routes WHERE virtual_model_id = ? AND is_active = 1",
    )
    .bind(virtual_model_id)
    .fetch_one(pool)
    .await
}

/// 分页窗口(AURUM_V1 D10;R8 名称序在分页下保持;ORION_V1 D6:`q` 模糊
/// 搜索(name LIKE,通配符转义单源 `db::like_escape`)。
/// APOGEE D1.5:`run_paged` 单源(AP16)。
pub async fn list_paged(
    pool: &sqlx::SqlitePool,
    q: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<VirtualModelRow>, i64), sqlx::Error> {
    let mut f = hermes_core_data::Filter::new();
    if let Some(raw) = q.map(str::trim).filter(|s| !s.is_empty()) {
        f.cond(
            "name LIKE ? ESCAPE '\\'",
            Some(hermes_core_data::Bind::Text(format!(
                "%{}%",
                super::like_escape(raw)
            ))),
        );
    }
    let page = hermes_router_db::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM virtual_models{}", f.where_sql()),
            list_sql: &format!(
                "SELECT * FROM virtual_models{} ORDER BY name COLLATE NOCASE, id",
                f.where_sql()
            ),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::test_pool;

    async fn seed(pool: &sqlx::SqlitePool, name: &str) -> VirtualModelRow {
        create(
            pool, name, "", 1_000_000, 2_000_000, 500_000, "normal", true,
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn list_paged_q_filters_and_escapes() {
        // ORION_V1 D6:平台模型 q 搜索 —— 命中/未命中/通配符字面转义/空白全量
        let (pool, _dir) = test_pool().await;
        seed(&pool, "GPT-4o").await;
        seed(&pool, "claude-3_5").await;
        let (rows, total) = list_paged(&pool, None, 10, 0).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(total, 2);
        let (rows, total) = list_paged(&pool, Some("gpt"), 10, 0).await.unwrap();
        assert_eq!(total, 1);
        assert_eq!(rows[0].name, "GPT-4o");
        // `_` 须字面匹配(like_escape 转义),不当单字符通配符消费
        let (_, total) = list_paged(&pool, Some("claude-3_5"), 10, 0).await.unwrap();
        assert_eq!(total, 1);
        let (_, total) = list_paged(&pool, Some("claude-35"), 10, 0).await.unwrap();
        assert_eq!(total, 0);
        // 空白 q = 全部
        let (_, total) = list_paged(&pool, Some("   "), 10, 0).await.unwrap();
        assert_eq!(total, 2);
    }

    /// LAWRENCIUM_V1 D5(令⑧):双倍率落库 + 有效费率派生 + DB 不变量。
    /// 断言点:缺省 1× / 落库原样回读 / 有效售价与有效收购价分叉 /
    /// `purchase > sale` 由 DB CHECK 拒绝(负毛利结构性不可能)。
    #[tokio::test]
    async fn multipliers_roundtrip_and_effective_rates() {
        let (pool, _dir) = test_pool().await;
        let row = seed(&pool, "multiplier-model").await;
        assert_eq!(row.sale_multiplier_ppm, 1_000_000);
        assert_eq!(row.purchase_multiplier_ppm, 1_000_000);
        set_multipliers(&pool, row.id, 1_500_000, 900_000)
            .await
            .unwrap();
        let row = find_by_id(&pool, row.id).await.unwrap().unwrap();
        assert_eq!(row.sale_multiplier_ppm, 1_500_000);
        assert_eq!(row.purchase_multiplier_ppm, 900_000);
        // 展示用有效费率:base 1_000_000 × 1.5 / × 0.9
        assert_eq!(row.effective_sale_rates().input_per_mtok, 1_500_000);
        assert_eq!(row.effective_purchase_rates().input_per_mtok, 900_000);
        // 结算:总额乘算(单次 1M prompt token)
        let metering = hermes_router_commerce::billing::TokenMetering {
            prompt: 1_000_000,
            ..Default::default()
        };
        let quote = row.price_book().quote(&metering);
        assert_eq!(quote.list_micros, 1_000_000, "原价 = 计价模式+模型价");
        assert_eq!(quote.sale_micros, 1_500_000);
        assert_eq!(quote.purchase_micros, 900_000);
        // DB CHECK:收购倍率不得高于出售倍率
        assert!(set_multipliers(&pool, row.id, 900_000, 1_000_000)
            .await
            .is_err());
    }

    /// COBALT_V1 D14(V355):档位后缀归一 —— 先剥后补,单源(写路径唯一入口)。
    #[test]
    fn tier_name_normalization_strips_then_appends() {
        // normal:剥任何既有档位后缀
        assert_eq!(normalize_tier_name("gpt-4o", "normal"), "gpt-4o");
        assert_eq!(normalize_tier_name("gpt-4o:test", "normal"), "gpt-4o");
        assert_eq!(normalize_tier_name("gpt-4o:free", "normal"), "gpt-4o");
        // test / free:补对应后缀(幂等 —— 再归一不变)
        assert_eq!(normalize_tier_name("gpt-4o", "test"), "gpt-4o:test");
        assert_eq!(normalize_tier_name("gpt-4o:free", "test"), "gpt-4o:test");
        assert_eq!(normalize_tier_name("gpt-4o", "free"), "gpt-4o:free");
        assert_eq!(normalize_tier_name("gpt-4o:test", "free"), "gpt-4o:free");
        assert_eq!(normalize_tier_name("gpt-4o:test", "test"), "gpt-4o:test");
        // 空白归一
        assert_eq!(normalize_tier_name("  m:test  ", "normal"), "m");
        // 闭集
        assert!(is_valid_tier("normal") && is_valid_tier("test") && is_valid_tier("free"));
        assert!(!is_valid_tier("premium"));
    }
}
