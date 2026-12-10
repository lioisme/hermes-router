//! 门槛驱动：账号已绑定邮箱(可选「已验证」)。

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::framework::{
    facts, ConditionDriver, ConditionProgress, DriverError, DriverManifest, FactSource, FactValue,
    FieldInput, FieldSpec,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    #[serde(default)]
    verified: bool,
}

static FIELDS: &[FieldSpec] = &[FieldSpec::new(
    "verified",
    "marketing.field.email_verified",
    FieldInput::Boolean,
)
.optional()
.default_bool(false)];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "email_bound",
    label_key: "marketing.gate.email_bound",
    fields: FIELDS,
};

pub struct EmailBound;

#[async_trait]
impl ConditionDriver for EmailBound {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        Ok(json!({ "verified": p.verified }))
    }

    async fn evaluate(
        &self,
        facts: &dyn FactSource,
        _user_id: &str,
        params: &Value,
    ) -> Result<ConditionProgress, DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        let evidence = json!({ "verified": p.verified });
        match facts.fact(facts::EMAIL_BOUND, &evidence).await? {
            FactValue::Flag(v) => Ok(ConditionProgress::flag(v, evidence)),
            FactValue::Count(n) => Ok(ConditionProgress::flag(n > 0, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(1, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &EmailBound }
}
