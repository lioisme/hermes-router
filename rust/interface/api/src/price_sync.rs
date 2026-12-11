//! 模型价格同步器(TOPAZ_V1 D3 / 不变量 V304/V305;COBALT_V1 D12 单轨化)。
//!
//! 职责:**从外部权威源拉取模型价格,直写平台模型的「三价」**
//! (`virtual_models.input/output/cache_price`)。
//!
//! **COBALT_V1 D12(第四十九次业主后令⑫;不变量 V352/V353)**:业主裁定
//! 「平台模型价格**就是原价、没有两种价格**」⇒ 旧的「原价三列」整体退役,
//! 同步器不再投影到旁挂的 `original_*`,而是**直写唯一价格轨**(三价);
//! 锁定位改为 `price_sync_locked`(1 = 不覆写本行三价)。
//!
//! # 单源适配器(业主 2026-12-03)
//!
//! 平台模型元数据/价格只认 **models.dev** 一个数据源(`https://models.dev/api.json`,
//! `provider -> models` 的 `cost` 四价);GitHub/通用出站前置代理与其他价格源已整链
//! 移除。抓取失败 = fail-closed,不写库。
//!
//! # 单位元数据
//!
//! 源的金额口径**声明在源定义上**(`PriceSourceKind::unit`),解析器只吐原始
//! 浮点数、换算统一走 `to_micros`。
//!
//! # 纪律
//!
//! * **出站复用 `AppState.http` 单源**(V304)—— 禁自建 `reqwest::Client`(C10 同律);
//! * **失败 fail-closed**:抓取/解析失败 ⇒ 返回 Err,**不写库**(原值保留,绝不静默清零);
//! * **匹配键归一**:`shared::modelvendor::normalize_model_id`(小写 + 去聚合前缀);
//! * **锁定位**:`price_sync_locked = 1` 的行同步跳过(V352)。

use std::collections::HashMap;

use sqlx::SqlitePool;

/// 一条价格记录(已换算为 **micro-USD / 1M tokens**,与 `virtual_models` 三价同轨)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceEntry {
    /// 上游模型标识(未归一;匹配时经 [`normalize_model_id`] 归一)
    pub model_id: String,
    pub input_micros: i64,
    pub output_micros: i64,
    pub cache_micros: i64,
    /// 缓存写入价(micro-USD / 1M;PLATINUM_V2 D3;0 = 未提供/免费)
    pub cache_write_micros: i64,
    /// **YTTERBIUM_V1 D5(令⑤):部分价缺失** —— output/cache 源未给 ⇒ true。
    /// 消费侧不得把缺项当 0 价/回落 input 价写入(那等于伪造价目);此标记供
    /// 观测面计数与写前 diff 决策。
    pub partial: bool,
}

/// 源的金额口径(YTTERBIUM_V1 D5 令⑤:单位声明化,禁按源写死换算)。
///
/// `PerToken` = 源给的是美元/token;`PerMillion` = 美元 / 1M tokens。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceUnit {
    PerToken,
    PerMillion,
}

impl PriceUnit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PerToken => "per_token",
            Self::PerMillion => "per_million",
        }
    }
}

/// 价格来源:唯一权威源 = models.dev(业主 2026-12-03 单源裁定)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceSourceKind {
    /// PLATINUM_V2 D3:models.dev 公共目录(provider -> models;cost 四价)
    ModelsDev,
}

impl PriceSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModelsDev => "models_dev",
        }
    }

    /// 路径参数解析(未知 ⇒ None ⇒ 端点 400)。
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "models_dev" | "models.dev" => Some(Self::ModelsDev),
            _ => None,
        }
    }

    /// 权威源 URL(单源字面量)。
    pub fn url(self) -> &'static str {
        match self {
            Self::ModelsDev => "https://models.dev/api.json",
        }
    }

    /// 金额口径(单位元数据;解析器据此换算)。
    pub fn unit(self) -> PriceUnit {
        match self {
            Self::ModelsDev => PriceUnit::PerToken,
        }
    }
}

/// 同步失败(端点映射 502 `price_sync_failed`;fail-closed:库零写入)。
#[derive(Debug)]
pub struct SyncError(pub String);

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for SyncError {}

/// 同步结果(端点出参;计数可核)。
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct SyncOutcome {
    /// 源内记录数
    pub fetched: usize,
    /// 本次写入原价的平台模型数
    pub updated: usize,
    /// 因锁定位跳过数
    pub skipped_locked: usize,
    /// LAWRENCIUM_V1 D5:因档位(free/test)跳过数 —— 平台买单档的价格
    /// 是补贴口径,自动同步不得改写(否则平台支出被外部源驱动)。
    pub skipped_tiered: usize,
    /// 无上游锚 / 源内未命中的平台模型数
    pub unmatched: usize,
    /// **YTTERBIUM_V1 D5(令⑤):源内部分价缺失条数**(缺 output 等)——
    /// 「通用、准确」的可观测判据:命中率之外再给一条质量轴。
    pub partial_source: usize,
    /// 命中条目属部分价(只写了 input/cache,output 保留原值)的平台模型数。
    pub partial_hit: usize,
}

/// 统一换算:源原始金额 → **micro-USD / 1M tokens**(与 `virtual_models` 三价同轨)。
///
/// **YTTERBIUM_V1 D5(令⑤):口径由 `PriceSourceKind::unit` 声明** ——
/// `PerToken` = USD/token × 1e6(token/1M)× 1e6(micros/USD);
/// `PerMillion` = USD/1M × 1e6。非有限 / 负值 ⇒ `None`(坏值不落 0 价,调用方
/// 计 `partial` 或跳过,YTTERBIUM_V1 令⑤「不回填伪造价」)。
fn to_micros(raw: f64, unit: PriceUnit) -> Option<i64> {
    if !raw.is_finite() || raw < 0.0 {
        return None;
    }
    let micros = match unit {
        PriceUnit::PerToken => raw * 1e12,
        PriceUnit::PerMillion => raw * 1e6,
    };
    if micros >= i64::MAX as f64 {
        Some(i64::MAX)
    } else {
        Some(micros.round() as i64)
    }
}

/// 向后兼容的单测入口(内部换算单源)。
#[cfg(test)]
fn per_token_to_micros(usd_per_token: f64) -> i64 {
    to_micros(usd_per_token, PriceUnit::PerToken).unwrap_or(0)
}

/// 归一匹配键(单源 = `shared::modelvendor::normalize_model_id`)。
pub fn normalize_model_id(model_id: &str) -> String {
    hermes_core_ai_lexicon::modelvendor::normalize_model_id(model_id)
}

/// 匹配键派生(D14 引擎):归一串 → 逐级剥前缀键(K1 全串,之后每剥一层网关
/// 前缀登记一键)。索引侧与锚侧对称调用同一函数 ⇒ 两串只要在任何一级相遇即可
/// 命中。键长 ≥ 4 才登记(防 `4o` 这类过短尾键跨型号误命中)。
pub fn match_keys_of(norm: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut cur = norm.to_string();
    loop {
        if cur.chars().count() >= 4 {
            keys.push(cur.clone());
        }
        // 剥一层网关/聚合商前缀(表在 normalize 已剥一档;此处剥**多档**,
        // 覆盖自建网关双层前缀 `relay-a-openai-gpt-4o`)
        let mut hit = None;
        for p in GATEWAY_PREFIXES {
            if let Some(rest) = cur.strip_prefix(p) {
                if !rest.is_empty() {
                    hit = Some(rest.to_string());
                }
                break;
            }
        }
        match hit {
            Some(next) => cur = next,
            None => break,
        }
    }
    // 平台/聚合目录的变体后缀(OpenRouter 风格):仅作为**额外**键,不改写规范名
    // (`:free` 是档位语义,不能把平台模型的 tier 抹掉)。
    for sfx in [
        ":free",
        ":beta",
        ":online",
        ":nitro",
        ":thinking",
        "-free",
        "-beta",
        "-online",
        "-nitro",
        "-thinking",
    ] {
        if let Some(base) = norm.strip_suffix(sfx) {
            keys.extend(match_keys_of(base));
        }
    }
    keys
}

/// 自建网关/中转站常见前缀(D14 扩充;与 shared::AGGREGATOR_PREFIXES 互补 ——
/// 那份住 shared 单源管**厂商识别**,本表管**价格匹配**的本地锚清洗)。
static GATEWAY_PREFIXES: &[&str] = &[
    "openai-", "api-", "chat-", "ai-", "gateway-", "proxy-", "relay-", "myrelay-", "hub-", "gpt-",
    "azure-",
];

/// 抓取指定源(出站经调用方注入的 `AppState.http` 单源;V304;URL 经前置代理,V353)。
pub async fn fetch_source(
    http: &reqwest::Client,
    kind: PriceSourceKind,
) -> Result<Vec<PriceEntry>, SyncError> {
    let url = kind.url();
    let resp = http
        .get(url)
        .timeout(std::time::Duration::from_secs(120))
        .send()
        .await
        .map_err(|e| SyncError(format!("{} fetch: {e}", kind.as_str())))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(SyncError(format!(
            "{} upstream status {status}",
            kind.as_str()
        )));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| SyncError(format!("{} body: {e}", kind.as_str())))?;
    match kind {
        PriceSourceKind::ModelsDev => parse_models_dev_prices(&text),
    }
}

/// models.dev 解析(PLATINUM_V2 D3;形状知识单源 = `catalog::modelsdev`)。
///
/// 只接 有 input 的条目(缺 input = 无可写价,不落伪 0);缺 output ⇒ partial;
/// cache_read/cache_write 缺 ⇒ 0(无缓存价模型的惯用表示)。
pub fn parse_models_dev_prices(text: &str) -> Result<Vec<PriceEntry>, SyncError> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| SyncError(format!("models_dev json: {e}")))?;
    let unit = PriceSourceKind::ModelsDev.unit();
    let mut out = Vec::new();
    for p in crate::catalog::modelsdev::parse_prices(&v) {
        let Some(input) = p.input.and_then(|f| to_micros(f, unit)) else {
            continue;
        };
        let output = p.output.and_then(|f| to_micros(f, unit));
        let cache = p.cache_read.and_then(|f| to_micros(f, unit)).unwrap_or(0);
        let cache_write = p.cache_write.and_then(|f| to_micros(f, unit)).unwrap_or(0);
        out.push(PriceEntry {
            model_id: p.model_id,
            input_micros: input,
            output_micros: output.unwrap_or(0),
            cache_micros: cache,
            cache_write_micros: cache_write,
            partial: output.is_none(),
        });
    }
    if out.is_empty() {
        return Err(SyncError("models_dev: no priced entries".into()));
    }
    Ok(out)
}

/// 平台模型 → 上游锚 投影行(取每平台模型**优先级最高**的活跃路由锚)。
#[derive(sqlx::FromRow)]
struct VmAnchorRow {
    vm_id: i64,
    locked: i64,
    /// LAWRENCIUM_V1 D5:档位(free/test 跳过同步)
    tier: String,
    anchor: Option<String>,
}

/// 同步核心(**纯**:入参已是源记录 ⇒ 可离线单测)。
///
/// 匹配键 = 平台模型挂靠上游模型的 `vendor_model_id` 归一形;命中 ⇒ **直写三价**
/// (`input/output/cache_price`,V352 单轨),锁定位行跳过。全程**单事务**;
/// 失败回滚(零半写)。
pub async fn run_sync_with_entries(
    pool: &SqlitePool,
    entries: &[PriceEntry],
) -> Result<SyncOutcome, SyncError> {
    run_sync_with_provenance(pool, entries, None, None, 0).await
}

/// 同 [`run_sync_with_entries`],额外写价格 provenance(source/ref/时间)。
pub async fn run_sync_with_provenance(
    pool: &SqlitePool,
    entries: &[PriceEntry],
    source: Option<&str>,
    source_ref: Option<&str>,
    synced_at: i64,
) -> Result<SyncOutcome, SyncError> {
    let rows: Vec<VmAnchorRow> = sqlx::query_as(
        "SELECT vm.id AS vm_id, vm.price_sync_locked AS locked, \
                vm.model_tier AS tier, pm.vendor_model_id AS anchor \
         FROM virtual_models vm \
         LEFT JOIN virtual_model_routes r ON r.virtual_model_id = vm.id AND r.is_active = 1 \
         LEFT JOIN physical_models pm ON pm.id = r.physical_model_id AND pm.is_active = 1 \
         ORDER BY vm.id, r.priority",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| SyncError(format!("anchor query: {e}")))?;

    // PROMETHIUM_V1 D14(业主第五十五次令⑲「优化价格同步器的算法引擎,目前大部分
    // 的模型都无法匹配」)匹配引擎重造:单一「归一全串等值」升级为**多键索引 +
    // 逐级回退**,且索引侧与锚侧对称使用同一套键派生(`match_keys_of`)。
    //
    // 失配根因(本批取证):
    //  ① 源目录常带命名空间(`deepseek/deepseek-chat`),归一剥 `/` 取末段后与
    //     本地锚(可能含自家渠道前缀)不等值;
    //  ② 本地锚挂自建网关前缀(`relay-a-gpt-4o` 等),聚合商前缀表(34 项)未覆盖;
    //  ③ 无活跃路由腿的锚 = NULL ⇒ 恒 unmatched(结构性,不属算法可解 —— 诚实计数)。
    //
    // 新键序(优先级从高到低,首个命中即用):
    //  K1 = 归一全串(旧行为,精确)
    //  K2 = 归一串的**末段**(再按 `-`/`.`/`:` 分段取尾,剥尽本地渠道前缀)
    //  K3 = 归一串剥聚合商/网关前缀后的全串
    // 索引优先级(YTTERBIUM_V1 D5 令⑤):**完整价条目先入索引** —— 同键冲突时
    // `or_insert` 保首见,故把 partial 条目排到后面(否则先到的 partial 会顶掉
    // 完整价,命中质量取决于源内声明序)。partial 只在其键没有完整条目时才占位。
    let mut ordered: Vec<&PriceEntry> = entries.iter().collect();
    ordered.sort_by_key(|e| e.partial);
    let mut by_key: HashMap<String, &PriceEntry> = HashMap::new();
    for e in ordered {
        for k in match_keys_of(&normalize_model_id(&e.model_id)) {
            by_key.entry(k).or_insert(e);
        }
    }

    // UNTRISEPTIUM_V1 令⑪(第一百三十五次业主令「算法标准、专业,杜绝匹配错误、
    // 匹配失败」):**目录规范 id 交叉对照** —— `model_catalog_entries` 里
    // `normalized_id ↔ canonical_id` 是登记过的别名关系(models.dev 规范名常带
    // 命名空间,本地锚常是短名),把这对关系双向扩进匹配键:锚串经目录桥接可
    // 命中源条目,消除「本地命名 ↔ 源命名隔一层目录别名」的漏配。查询 best-effort
    // (目录表缺失/空 = 无桥接,退回原多键等值;不因可选增强而失败)。
    let crosswalk: HashMap<String, Vec<String>> =
        match sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT normalized_id, canonical_id FROM model_catalog_entries \
         WHERE canonical_id IS NOT NULL AND canonical_id != ''",
        )
        .fetch_all(pool)
        .await
        {
            Ok(rows) => {
                let mut map: HashMap<String, Vec<String>> = HashMap::new();
                for (normalized, canonical) in rows {
                    let Some(canonical) = canonical else { continue };
                    let n_keys = match_keys_of(&normalize_model_id(&normalized));
                    let c_keys = match_keys_of(&normalize_model_id(&canonical));
                    for k in &n_keys {
                        for c in &c_keys {
                            if k != c {
                                map.entry(k.clone()).or_default().push(c.clone());
                            }
                        }
                    }
                    for k in &c_keys {
                        for n in &n_keys {
                            if k != n {
                                map.entry(k.clone()).or_default().push(n.clone());
                            }
                        }
                    }
                }
                map
            }
            Err(e) => {
                // 目录表缺失/查询失败 = 无桥接(退回原多键等值;可选增强不反噬主流程)
                tracing::warn!("catalog crosswalk unavailable: {e}");
                HashMap::new()
            }
        };

    // 每 vm 取首个非空锚(优先级最高)
    let mut first_anchor: HashMap<i64, (i64, String, Option<String>)> = HashMap::new();
    for r in rows {
        let entry = first_anchor
            .entry(r.vm_id)
            .or_insert((r.locked, r.tier.clone(), None));
        // AT-PR-07:取「首个非空锚」而非「首个锚」——SQLite NULL 先排,首路由停用时
        // 旧形态会把后续有效路由全部忽略。
        if entry.2.is_none() {
            entry.2 = r.anchor;
        }
    }

    let mut outcome = SyncOutcome {
        fetched: entries.len(),
        ..Default::default()
    };
    outcome.partial_source = partial_source_count(entries);
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| SyncError(e.to_string()))?;
    // 写形态(PLUMBUM_V1 D5 / 审计 PB-61/PB-81):旧形态**逐 vm 一条 UPDATE**
    // (逐行不同值 ⇒ 不适用同值 `IN (…)` 折法)= N 个语句窗口,与请求路径落账争锁。
    // 折法 = 先在内存里判定,再「临时映射表 + 单条 UPDATE」——
    // `output_micros` 为 NULL 即 partial(COALESCE 保留原 output,语义逐字不变:
    // YTTERBIUM_V1 D5 令⑤「缺 output 的条目不写 output 伪值」)。
    let mut mapped: Vec<(i64, i64, i64, i64, Option<i64>)> = Vec::new();
    for (vm_id, (locked, tier, anchor)) in first_anchor {
        if locked != 0 {
            outcome.skipped_locked += 1;
            continue;
        }
        // LAWRENCIUM_V1 D5:平台买单档(free/test)的价格是补贴口径,
        // 自动同步不得改写;只同步 normal 档。
        if tier != "normal" {
            outcome.skipped_tiered += 1;
            continue;
        }
        // 命中序:原键优先,其次目录交叉键(一层桥接;键长纪律由 match_keys_of 保证)
        let hit = anchor.as_deref().map(normalize_model_id).and_then(|n| {
            let keys = match_keys_of(&n);
            let mut tried = keys.clone();
            for k in &keys {
                if let Some(extra) = crosswalk.get(k) {
                    tried.extend(extra.iter().cloned());
                }
            }
            tried.iter().find_map(|k| by_key.get(k).copied())
        });
        let Some(hit) = hit else {
            outcome.unmatched += 1;
            continue;
        };
        if hit.partial {
            outcome.partial_hit += 1;
            mapped.push((
                vm_id,
                hit.input_micros,
                hit.cache_micros,
                hit.cache_write_micros,
                None,
            ));
        } else {
            mapped.push((
                vm_id,
                hit.input_micros,
                hit.cache_micros,
                hit.cache_write_micros,
                Some(hit.output_micros),
            ));
        }
        outcome.updated += 1;
    }
    if !mapped.is_empty() {
        sqlx::query("DROP TABLE IF EXISTS temp._ps_price_map")
            .execute(&mut *tx)
            .await
            .map_err(|e| SyncError(e.to_string()))?;
        sqlx::query(
            "CREATE TEMP TABLE _ps_price_map (vm_id INTEGER PRIMARY KEY, \
             input_micros INTEGER NOT NULL, cache_micros INTEGER NOT NULL, \
             cache_write_micros INTEGER NOT NULL, output_micros INTEGER)",
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| SyncError(e.to_string()))?;
        let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "INSERT INTO temp._ps_price_map \
             (vm_id, input_micros, cache_micros, cache_write_micros, output_micros) ",
        );
        qb.push_values(
            mapped.iter(),
            |mut b, (vm_id, input, cache, cache_write, output)| {
                b.push_bind(*vm_id)
                    .push_bind(*input)
                    .push_bind(*cache)
                    .push_bind(*cache_write)
                    .push_bind(*output);
            },
        );
        qb.build()
            .execute(&mut *tx)
            .await
            .map_err(|e| SyncError(e.to_string()))?;
        sqlx::query(
            "UPDATE virtual_models SET \
               input_price  = (SELECT input_micros  FROM temp._ps_price_map WHERE vm_id = virtual_models.id), \
               cache_price  = (SELECT cache_micros  FROM temp._ps_price_map WHERE vm_id = virtual_models.id), \
               cache_write_price = (SELECT cache_write_micros FROM temp._ps_price_map WHERE vm_id = virtual_models.id), \
               output_price = COALESCE((SELECT output_micros FROM temp._ps_price_map WHERE vm_id = virtual_models.id), output_price), \
               price_source = COALESCE(?, price_source), \
               price_source_ref = COALESCE(?, price_source_ref), \
               price_synced_at = CASE WHEN ? > 0 THEN ? ELSE price_synced_at END \
             WHERE id IN (SELECT vm_id FROM temp._ps_price_map)",
        )
        .bind(source)
        .bind(source_ref)
        .bind(synced_at)
        .bind(synced_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| SyncError(format!("batch price update: {e}")))?;
        // RUTHERFORDIUM D5(RT-E1,令⑥):同步改价**同事务写价格版本行**并把
        // `price_version_id` 指向新版本 —— 否则调用的版本冻结引用在同步后失真
        // (call_logs 回放按旧版本价重算 ⇄ 实收对不上;LAWRENCIUM D8 的
        // 「每次基准价变更同事务写版本」不变量对同步路径同样成立)。
        sqlx::query(
            "INSERT INTO price_versions (scope, scope_id, version, price_json, effective_at, created_by, reason, created_at) \
             SELECT 'platform_model', m.vm_id, \
                    COALESCE((SELECT MAX(version) FROM price_versions pv WHERE pv.scope = 'platform_model' AND pv.scope_id = m.vm_id), 0) + 1, \
                    json_object( \
                      'pricing_mode', vm.pricing_mode, \
                      'input_price', m.input_micros, \
                      'output_price', COALESCE(m.output_micros, vm.output_price), \
                      'cache_price', m.cache_micros, \
                      'cache_write_price', m.cache_write_micros, \
                      'price_per_request_micros', vm.price_per_request_micros, \
                      'sale_multiplier_ppm', vm.sale_multiplier_ppm, \
                      'purchase_multiplier_ppm', vm.purchase_multiplier_ppm, \
                      'model_tier', vm.model_tier), \
                    ?, NULL, 'price_sync', ? \
             FROM temp._ps_price_map m JOIN virtual_models vm ON vm.id = m.vm_id",
        )
        .bind(synced_at)
        .bind(synced_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| SyncError(format!("price version snapshot: {e}")))?;
        sqlx::query(
            "UPDATE virtual_models SET price_version_id = ( \
               SELECT pv.id FROM price_versions pv \
               WHERE pv.scope = 'platform_model' AND pv.scope_id = virtual_models.id \
               ORDER BY pv.version DESC LIMIT 1 \
             ) WHERE id IN (SELECT vm_id FROM temp._ps_price_map)",
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| SyncError(format!("price version pointer: {e}")))?;
    }
    tx.commit().await.map_err(|e| SyncError(e.to_string()))?;
    Ok(outcome)
}

/// 源侧部分价条目计数(YTTERBIUM_V1 D5 观测轴)。
fn partial_source_count(entries: &[PriceEntry]) -> usize {
    entries.iter().filter(|e| e.partial).count()
}

/// 抓取 + 同步(fail-closed:抓取失败 ⇒ 不写库)。
pub async fn run_sync(
    pool: &SqlitePool,
    http: &reqwest::Client,
    kind: PriceSourceKind,
) -> Result<SyncOutcome, SyncError> {
    let entries = fetch_source(http, kind).await?;
    let now = hermes_core_primitives::time::now_epoch();
    run_sync_with_provenance(pool, &entries, Some(kind.as_str()), Some(kind.url()), now).await
}

/// 价格覆盖态(端点 `GET /admin/price-sync/status` 出参)。
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct SyncStatus {
    /// 平台模型总数
    pub total: i64,
    /// 已同步价格的平台模型数(任一价 > 0)
    pub synced: i64,
    /// 锁定价格的平台模型数
    pub locked: i64,
}

pub async fn status(pool: &SqlitePool) -> Result<SyncStatus, sqlx::Error> {
    let (total, synced, locked): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), \
                COALESCE(SUM(CASE WHEN input_price > 0 \
                                    OR output_price > 0 THEN 1 ELSE 0 END), 0), \
                COALESCE(SUM(price_sync_locked), 0) \
         FROM virtual_models",
    )
    .fetch_one(pool)
    .await?;
    Ok(SyncStatus {
        total,
        synced,
        locked,
    })
}

/// 自动同步:**models.dev 单源**,受 `price_auto_sync_enabled` +
/// `price_sync_interval_hours` 双闸控制。
pub async fn run_auto_sync(pool: &SqlitePool, http: &reqwest::Client) -> Result<usize, SyncError> {
    let enabled = hermes_router_platform::db::settings::price_auto_sync_enabled(pool)
        .await
        .map_err(|e| SyncError(format!("price auto sync setting: {e}")))?;
    if !enabled {
        return Ok(0);
    }
    let interval_hours = hermes_router_platform::db::settings::price_sync_interval_hours(pool)
        .await
        .map_err(|e| SyncError(format!("price sync interval: {e}")))?
        .max(1);
    let kind = PriceSourceKind::ModelsDev;
    let now = hermes_core_primitives::time::now_epoch();
    if let Some(last) = crate::db::catalog::last_success_at(pool, kind.as_str())
        .await
        .map_err(|e| SyncError(format!("price last run: {e}")))?
    {
        if now.saturating_sub(last) < interval_hours.saturating_mul(3600) {
            return Ok(0);
        }
    }
    let started = std::time::Instant::now();
    let result = run_sync(pool, http, kind).await;
    let finished = hermes_core_primitives::time::now_epoch();
    let run = crate::db::catalog::SyncRun {
        detail_json: None,
        source: kind.as_str().to_string(),
        started_at: now,
        finished_at: Some(finished),
        duration_ms: Some(started.elapsed().as_millis() as i64),
        fetched: result.as_ref().map(|o| o.fetched as i64).unwrap_or(0),
        updated: result.as_ref().map(|o| o.updated as i64).unwrap_or(0),
        skipped_locked: result
            .as_ref()
            .map(|o| o.skipped_locked as i64)
            .unwrap_or(0),
        unmatched: result.as_ref().map(|o| o.unmatched as i64).unwrap_or(0),
        partial_source: result
            .as_ref()
            .map(|o| o.partial_source as i64)
            .unwrap_or(0),
        partial_hit: result.as_ref().map(|o| o.partial_hit as i64).unwrap_or(0),
        error: result
            .as_ref()
            .err()
            .map(|e| e.0.chars().take(1000).collect()),
    };
    if let Err(e) = crate::db::catalog::insert_run(pool, &run).await {
        tracing::warn!(error = %e, "price sync run history write failed");
    }
    match &result {
        Ok(outcome) => {
            let _ = crate::db::catalog::record_source_result(
                pool,
                kind.as_str(),
                finished,
                None,
                None,
                None,
            )
            .await;
            Ok(outcome.updated)
        }
        Err(e) => {
            let _ = crate::db::catalog::record_source_result(
                pool,
                kind.as_str(),
                finished,
                Some(&e.0),
                None,
                None,
            )
            .await;
            Err(SyncError(e.0.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_token_conversion_matches_micro_usd_per_mtok() {
        // $3/1M tokens = 3e-6 USD/token → 3_000_000 micros/1M
        assert_eq!(per_token_to_micros(3e-6), 3_000_000);
        assert_eq!(per_token_to_micros(1.5e-6), 1_500_000);
        assert_eq!(per_token_to_micros(0.0), 0);
        // 坏值防御
        assert_eq!(per_token_to_micros(-1.0), 0);
        assert_eq!(per_token_to_micros(f64::NAN), 0);
        assert_eq!(per_token_to_micros(f64::INFINITY), 0);
    }

    #[test]
    fn models_dev_parses_provider_map_and_cache_write() {
        let text = r#"{
          "anthropic": {"models": {
            "claude-sonnet-4-5": {
              "name": "Claude Sonnet 4.5",
              "cost": {"input": 0.000003, "output": 0.000015,
                       "cache_read": 0.0000003, "cache_write": 0.00000375},
              "modalities": {"output": ["text"]}
            },
            "claude-old": {"status": "deprecated", "cost": {"input": 1.0, "output": 2.0}},
            "gpt-image-1": {"cost": {"input": 0.00001, "output": 0.00002},
                            "modalities": {"output": ["image"]}}
          }},
          "openai": {"models": {
            "gpt-4o": {"cost": {"input": 0.0000025, "output": 0.00001},
                       "modalities": {"output": ["text"]}}
          }}
        }"#;
        let got = parse_models_dev_prices(text).unwrap();
        let ids: Vec<&str> = got.iter().map(|e| e.model_id.as_str()).collect();
        assert!(ids.contains(&"claude-sonnet-4-5"));
        assert!(ids.contains(&"gpt-4o"));
        assert!(!ids.contains(&"claude-old"), "deprecated 不导入");
        assert!(!ids.contains(&"gpt-image-1"), "非文本输出不导入");
        let c = got
            .iter()
            .find(|e| e.model_id == "claude-sonnet-4-5")
            .unwrap();
        assert_eq!(c.input_micros, 3_000_000);
        assert_eq!(c.output_micros, 15_000_000);
        assert_eq!(c.cache_micros, 300_000);
        assert_eq!(c.cache_write_micros, 3_750_000);
    }

    #[test]
    fn source_kind_parse_and_urls_are_stable() {
        assert_eq!(
            PriceSourceKind::parse("models_dev"),
            Some(PriceSourceKind::ModelsDev)
        );
        assert_eq!(
            PriceSourceKind::parse("models.dev"),
            Some(PriceSourceKind::ModelsDev)
        );
        assert_eq!(PriceSourceKind::parse("bogus"), None);
        assert!(PriceSourceKind::ModelsDev.url().contains("models.dev"));
    }

    // ── PROMETHIUM_V1 D14(令⑲)匹配引擎黄金用例 ────────────────────────────
    #[test]
    fn match_keys_cover_namespace_and_gateway_prefixes() {
        // 源带命名空间 vs 本地锚不带:K1 全串不等,但两侧 K2 末段(K1 相同则最先命中)
        let anchor = normalize_model_id("deepseek-chat"); // = "deepseek-chat"
        let src = normalize_model_id("deepseek/deepseek-chat"); // 末段 = "deepseek-chat"
        assert_eq!(anchor, src, "归一剥命名空间后应等值");
        // 本地网关前缀:gateway-gpt-4o 归一后剥出 gpt-4o
        let local = normalize_model_id("gateway-gpt-4o");
        assert_eq!(local, "gateway-gpt-4o");
        let keys = match_keys_of(&local);
        assert!(
            keys.contains(&"gpt-4o".to_string()),
            "K2/K3 应剥网关前缀:{keys:?}"
        );
        // 源侧 openrouter/gpt-4o 归一 = "gpt-4o" ⇒ K1 相遇
        let src_keys = match_keys_of(&normalize_model_id("openrouter/gpt-4o"));
        assert!(
            src_keys.iter().any(|k| keys.contains(k)),
            "锚源应在任一级相遇"
        );
        // 双层前缀:K3 剥至不动点
        let dbl = match_keys_of(&normalize_model_id("gateway-openai-gpt-4o"));
        assert!(
            dbl.contains(&"gpt-4o".to_string()),
            "双层前缀应剥尽:{dbl:?}"
        );
    }

    #[test]
    fn match_keys_reject_over_short_tails() {
        // 键 = 全串与逐层剥前缀串;**禁切尾段**(防 `4o` 这类跨型号过短键误命中)
        let keys = match_keys_of("gpt-4o");
        assert!(
            !keys.contains(&"4o".to_string()),
            "过短尾段禁入索引:{keys:?}"
        );
        assert!(
            !keys.contains(&"mini".to_string()),
            "尾段永不单独成键:{keys:?}"
        );
        // 剥前缀梯子只产前缀剥离串
        let local = match_keys_of("gateway-gpt-4o");
        assert_eq!(
            local,
            vec!["gateway-gpt-4o".to_string(), "gpt-4o".to_string()]
        );
    }

    #[test]
    fn replay_typical_misses_now_hit() {
        // AC-PM7 语料回放:12 组「旧引擎(仅 K1)失配」的典型形态 ——
        // 新引擎在 K2/K3 级相遇即命中(≥2 键交集 = 新旧判定分歧点)
        const CASES: &[(&str, &str)] = &[
            // (本地锚, 源条目) — 旧 K1 归一后不等
            ("gateway-gpt-4o", "openrouter/gpt-4o"), // 本地网关前缀
            ("proxy-claude-sonnet-4", "anthropic/claude-sonnet-4"), // 第二个中转前缀
            ("myrelay-gemini-2.5-pro", "google/gemini-2.5-pro"), // 自建中转前缀
            ("deepseek-v3", "deepseek/deepseek-v3"), // 源命名空间(旧归一已剥,对照组)
            ("qwen3-235b", "Qwen/Qwen3-235B"),       // 大小写 + 命名空间
            ("llama-3.3-70b", "meta-llama/Llama-3.3-70B"),
            ("glm-4.6", "z-ai/glm-4.6"), // 厂商 ns
            ("kimi-k2", "moonshotai/Kimi-K2"),
            ("mixtral-8x22b", "mistralai/Mixtral-8x22B"),
            ("openai-gpt-4.1-mini", "openai/gpt-4.1-mini"), // 双方都带 openai 前缀
            ("azure-gpt-4o", "azure/gpt-4o"),
            ("proxy-deepseek-r1", "deepseek/deepseek-r1"),
        ];
        let mut hits = 0;
        for (anchor, src) in CASES {
            let a = normalize_model_id(anchor);
            let s_keys = match_keys_of(&normalize_model_id(src));
            let hit = match_keys_of(&a).iter().any(|k| s_keys.contains(k));
            if hit {
                hits += 1;
            } else {
                eprintln!(
                    "仍失配: anchor={anchor} norm={a} keys={:?}",
                    match_keys_of(&a)
                );
            }
        }
        assert!(hits >= 10, "回放命中率 {hits}/12 不足(新引擎应 ≥10)");
    }

    #[test]
    fn normalize_key_is_case_folded() {
        assert_eq!(normalize_model_id("GPT-4O"), normalize_model_id("gpt-4o"));
    }

    /// 平台模型 ↔ models.dev 的兼容性:大小写、命名空间、日期戳、`:free` 后缀。
    #[test]
    fn match_keys_are_case_namespace_date_and_suffix_compatible() {
        let id = normalize_model_id("openai/GPT-4O-2024-08-06");
        assert_eq!(id, "gpt-4o", "命名空间 + 日期戳必须归一");
        assert!(match_keys_of(&id).iter().any(|k| k == "gpt-4o"));
        let free = normalize_model_id("glm-4.5:free");
        let free_base = normalize_model_id("glm-4.5");
        assert!(
            match_keys_of(&free).contains(&free_base),
            "`:free` 必须派生基础键(规范名不改)"
        );
        let latest = normalize_model_id("GLM-5.3-LATEST");
        assert_eq!(latest, "glm-5-3");
    }
}
