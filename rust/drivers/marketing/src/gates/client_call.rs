//! 条件驱动：使用指定客户端产生过成功调用(原子条件:一个 client 一条)。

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
    client: String,
}

static FIELDS: &[FieldSpec] =
    &[FieldSpec::new("client", "marketing.field.client", FieldInput::Select).options("clients")];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "client_call",
    label_key: "marketing.driver.client_call",
    fields: FIELDS,
};

pub struct ClientCall;

#[async_trait]
impl ConditionDriver for ClientCall {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        let client = p.client.trim().to_ascii_lowercase();
        if client.is_empty() || client.chars().count() > 64 {
            return Err("client must be 1..=64 chars".into());
        }
        Ok(json!({ "client": client }))
    }

    async fn validate_refs(
        &self,
        catalog: &dyn CatalogSource,
        params: &Value,
    ) -> Result<(), DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        if !catalog.contains("client", &p.client).await? {
            return Err(DriverError::new(
                "invalid_reward_config",
                422,
                format!(
                    "client '{}' is not an active identification entry",
                    p.client
                ),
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
        let evidence = json!({ "client": p.client });
        match facts.fact(facts::CLIENT_CALLED, &evidence).await? {
            FactValue::Flag(v) => Ok(ConditionProgress::flag(v, evidence)),
            FactValue::Count(n) => Ok(ConditionProgress::flag(n > 0, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(1, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &ClientCall }
}
