//! 门槛驱动：已绑定指定第三方平台(原子门槛:一个平台一条)。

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
    provider: String,
}

static FIELDS: &[FieldSpec] =
    &[
        FieldSpec::new("provider", "marketing.field.provider", FieldInput::Select)
            .options("providers"),
    ];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "provider_bound",
    label_key: "marketing.gate.provider_bound",
    fields: FIELDS,
};

pub struct ProviderBound;

#[async_trait]
impl ConditionDriver for ProviderBound {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        let provider = p.provider.trim().to_ascii_lowercase();
        if provider.is_empty() || provider.chars().count() > 64 {
            return Err("provider must be 1..=64 chars".into());
        }
        Ok(json!({ "provider": provider }))
    }

    async fn validate_refs(
        &self,
        catalog: &dyn CatalogSource,
        params: &Value,
    ) -> Result<(), DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        if !catalog.contains("provider", &p.provider).await? {
            return Err(DriverError::new(
                "invalid_reward_config",
                422,
                format!("provider '{}' is not configured or disabled", p.provider),
            ));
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
        let evidence = json!({ "provider": p.provider });
        match facts.fact(facts::PROVIDER_BOUND, &evidence).await? {
            FactValue::Flag(v) => Ok(ConditionProgress::flag(v, evidence)),
            FactValue::Count(n) => Ok(ConditionProgress::flag(n > 0, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(1, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &ProviderBound }
}
