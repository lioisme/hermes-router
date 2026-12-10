//! 门槛驱动：累计 Token 消耗达到阈值(可选模型、可选窗口)。

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::framework::{
    facts, CatalogSource, ConditionDriver, ConditionProgress, DriverError, DriverManifest,
    FactSource, FactValue, FieldInput, FieldSpec,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    tokens: i64,
    #[serde(default)]
    model_id: Option<i64>,
    #[serde(default)]
    window_days: Option<i64>,
}

static FIELDS: &[FieldSpec] = &[
    FieldSpec::new("tokens", "marketing.field.tokens", FieldInput::Integer)
        .min(1)
        .default_int(1000),
    FieldSpec::new("model_id", "marketing.field.model", FieldInput::Select)
        .options("models")
        .numeric()
        .optional(),
    FieldSpec::new(
        "window_days",
        "marketing.field.window_days",
        FieldInput::Integer,
    )
    .min(1)
    .optional(),
];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "token_usage",
    label_key: "marketing.gate.token_usage",
    fields: FIELDS,
};

pub struct TokenUsageGate;

#[async_trait]
impl ConditionDriver for TokenUsageGate {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        if p.tokens <= 0 {
            return Err("tokens must be positive".into());
        }
        if p.model_id.is_some_and(|id| id <= 0) {
            return Err("model_id must be positive".into());
        }
        if p.window_days.is_some_and(|d| d <= 0) {
            return Err("window_days must be positive".into());
        }
        Ok(json!({
            "tokens": p.tokens,
            "model_id": p.model_id,
            "window_days": p.window_days,
        }))
    }

    async fn validate_refs(
        &self,
        catalog: &dyn CatalogSource,
        params: &Value,
    ) -> Result<(), DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        if let Some(model_id) = p.model_id {
            if !catalog.contains("model", &model_id.to_string()).await? {
                return Err(DriverError::new(
                    "invalid_reward_config",
                    422,
                    format!("model {model_id} not found"),
                ));
            }
        }
        Ok(())
    }

    async fn evaluate(
        &self,
        facts: &dyn FactSource,
        _user_id: &str,
        params: &Value,
    ) -> Result<ConditionProgress, DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        let evidence = json!({
            "tokens": p.tokens,
            "model_id": p.model_id,
            "window_days": p.window_days,
        });
        let args = json!({ "model_id": p.model_id, "window_days": p.window_days });
        match facts.fact(facts::TOKEN_USAGE, &args).await? {
            FactValue::Count(n) => Ok(ConditionProgress::count(n, p.tokens, evidence)),
            FactValue::Flag(v) => Ok(ConditionProgress::count(i64::from(v), p.tokens, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(p.tokens, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &TokenUsageGate }
}
