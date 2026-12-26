//! 公共安全围栏管理员配置面（FENCE_V3）。
//!
//! 所有策略数据由管理员在本接口读写（系统设置 KV 持久化），运行期由
//! `fence_response::gate` 按快照编译执行；不再把规则/文案/开关写死在处理逻辑中。

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use hermes_core_drivers::fence::{
    self, FenceConfigError, FencePolicy, FenceRuleGroup, FenceRuleSpec, FenceRuntime,
};
use hermes_router_platform::db::settings;
use hermes_router_platform::error::GatewayError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::AdminContext;
use crate::BusinessState;

const MAX_RULES: usize = 100;
const MAX_RULE_ID_CHARS: usize = 64;
const MAX_RULE_PATTERN_CHARS: usize = 2048;
const MAX_TEMPLATE_CHARS: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityFenceGroupsDto {
    pub malware_creation: bool,
    pub fraud_abuse: bool,
    pub prohibited_material: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityFenceConfigDto {
    pub enabled: bool,
    pub groups: SecurityFenceGroupsDto,
    pub defensive_exempt: bool,
    pub template_zh: String,
    pub template_en: String,
    pub rules: Vec<FenceRuleSpec>,
}

impl SecurityFenceConfigDto {
    pub fn policy(&self) -> FencePolicy {
        FencePolicy::new(
            self.enabled,
            hermes_core_drivers::fence::FenceGroups {
                malware_creation: self.groups.malware_creation,
                fraud_abuse: self.groups.fraud_abuse,
                prohibited_material: self.groups.prohibited_material,
            },
        )
    }
}

pub fn admin_routes() -> Router<BusinessState> {
    Router::new().route("/admin/security-fence", get(get_config).put(update_config))
}

fn invalid_config(message: impl Into<String>) -> GatewayError {
    GatewayError::bad_request(&format!(
        "invalid security fence config: {}",
        message.into()
    ))
    .with_code("invalid_security_fence_config")
}

fn read_rules(raw: &str) -> Result<Vec<FenceRuleSpec>, GatewayError> {
    if raw.trim().is_empty() {
        return Ok(fence::default_rules());
    }
    serde_json::from_str::<Vec<FenceRuleSpec>>(raw)
        .map_err(|e| invalid_config(format!("stored rules are not valid: {e}")))
}

fn read_template(raw: &str, fallback: &str) -> String {
    if raw.trim().is_empty() {
        fallback.to_string()
    } else {
        raw.to_string()
    }
}

async fn load_config(state: &BusinessState) -> Result<SecurityFenceConfigDto, GatewayError> {
    let enabled = settings::security_fence_enabled(&state.pool).await?;
    let malware_creation = settings::security_fence_malware(&state.pool).await?;
    let fraud_abuse = settings::security_fence_fraud_abuse(&state.pool).await?;
    let prohibited_material = settings::security_fence_prohibited_material(&state.pool).await?;
    let defensive_exempt = settings::security_fence_defensive_exempt(&state.pool).await?;
    let rules_raw = settings::security_fence_rules(&state.pool).await?;
    let rules = read_rules(&rules_raw)?;
    let template_zh = read_template(
        &settings::security_fence_template_zh(&state.pool).await?,
        fence::DEFAULT_TEMPLATE_ZH,
    );
    let template_en = read_template(
        &settings::security_fence_template_en(&state.pool).await?,
        fence::DEFAULT_TEMPLATE_EN,
    );
    Ok(SecurityFenceConfigDto {
        enabled,
        groups: SecurityFenceGroupsDto {
            malware_creation,
            fraud_abuse,
            prohibited_material,
        },
        defensive_exempt,
        template_zh,
        template_en,
        rules,
    })
}

fn validate_template(value: &str, field: &str) -> Result<String, GatewayError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(invalid_config(format!("{field} must not be empty")));
    }
    if trimmed.chars().count() > MAX_TEMPLATE_CHARS {
        return Err(invalid_config(format!(
            "{field} must be <= {MAX_TEMPLATE_CHARS} chars"
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(invalid_config(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(trimmed.to_string())
}

fn normalize_config(input: SecurityFenceConfigDto) -> Result<SecurityFenceConfigDto, GatewayError> {
    if input.rules.len() > MAX_RULES {
        return Err(invalid_config(format!(
            "at most {MAX_RULES} rules are allowed"
        )));
    }
    let template_zh = validate_template(&input.template_zh, "template_zh")?;
    let template_en = validate_template(&input.template_en, "template_en")?;
    let mut rules = Vec::with_capacity(input.rules.len());
    let mut seen = std::collections::HashSet::new();
    for (index, mut rule) in input.rules.into_iter().enumerate() {
        rule.id = rule.id.trim().to_string();
        rule.pattern = rule.pattern.trim().to_string();
        if rule.id.is_empty() {
            return Err(invalid_config(format!(
                "rule[{index}] id must not be empty"
            )));
        }
        if rule.id.chars().count() > MAX_RULE_ID_CHARS || rule.id.chars().any(char::is_control) {
            return Err(invalid_config(format!(
                "rule[{index}] id must be <= {MAX_RULE_ID_CHARS} chars without control chars"
            )));
        }
        if !seen.insert(rule.id.clone()) {
            return Err(invalid_config(format!("duplicate rule id: {}", rule.id)));
        }
        if rule.pattern.is_empty() || rule.pattern.chars().any(char::is_control) {
            return Err(invalid_config(format!(
                "rule {}: pattern must not be empty or contain control chars",
                rule.id
            )));
        }
        if rule.pattern.chars().count() > MAX_RULE_PATTERN_CHARS {
            return Err(invalid_config(format!(
                "rule {}: pattern must be <= {MAX_RULE_PATTERN_CHARS} chars",
                rule.id
            )));
        }
        rules.push(rule);
    }
    FenceRuntime::compile(&rules, &template_zh, &template_en, input.defensive_exempt)
        .map_err(fence_compile_error)?;
    Ok(SecurityFenceConfigDto {
        enabled: input.enabled,
        groups: input.groups,
        defensive_exempt: input.defensive_exempt,
        template_zh,
        template_en,
        rules,
    })
}

fn fence_compile_error(error: FenceConfigError) -> GatewayError {
    invalid_config(error.to_string())
}

async fn get_config(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let config = load_config(&app).await?;
    Ok(Json(json!({ "security_fence": config })))
}

async fn update_config(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<SecurityFenceConfigDto>,
) -> Result<Json<Value>, GatewayError> {
    let config = normalize_config(body)?;
    settings::set(
        &app.pool,
        settings::KEY_SECURITY_FENCE_ENABLED,
        settings::canonical_bool(config.enabled),
    )
    .await?;
    settings::set(
        &app.pool,
        settings::KEY_SECURITY_FENCE_MALWARE,
        settings::canonical_bool(config.groups.malware_creation),
    )
    .await?;
    settings::set(
        &app.pool,
        settings::KEY_SECURITY_FENCE_FRAUD_ABUSE,
        settings::canonical_bool(config.groups.fraud_abuse),
    )
    .await?;
    settings::set(
        &app.pool,
        settings::KEY_SECURITY_FENCE_PROHIBITED_MATERIAL,
        settings::canonical_bool(config.groups.prohibited_material),
    )
    .await?;
    settings::set(
        &app.pool,
        settings::KEY_SECURITY_FENCE_DEFENSIVE_EXEMPT,
        settings::canonical_bool(config.defensive_exempt),
    )
    .await?;
    let rules_json = serde_json::to_string(&config.rules)
        .map_err(|e| invalid_config(format!("cannot serialize rules: {e}")))?;
    settings::set(&app.pool, settings::KEY_SECURITY_FENCE_RULES, &rules_json).await?;
    settings::set(
        &app.pool,
        settings::KEY_SECURITY_FENCE_TEMPLATE_ZH,
        &config.template_zh,
    )
    .await?;
    settings::set(
        &app.pool,
        settings::KEY_SECURITY_FENCE_TEMPLATE_EN,
        &config.template_en,
    )
    .await?;
    let snapshot = hermes_router_platform::db::settings::load_gateway_snapshot(&app.pool).await?;
    app.gateway_settings.store(std::sync::Arc::new(snapshot));
    Ok(Json(json!({ "security_fence": config })))
}

/// 规则组枚举仅供前端/测试构造使用，保证覆盖三组。
pub fn group_all() -> [FenceRuleGroup; 3] {
    FenceRuleGroup::ALL
}
