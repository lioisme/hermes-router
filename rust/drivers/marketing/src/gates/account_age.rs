//! 门槛驱动：账号年龄达到 N 天。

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
    days: i64,
}

static FIELDS: &[FieldSpec] =
    &[
        FieldSpec::new("days", "marketing.field.days", FieldInput::Integer)
            .min(1)
            .default_int(30),
    ];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "account_age",
    label_key: "marketing.gate.account_age",
    fields: FIELDS,
};

pub struct AccountAge;

#[async_trait]
impl ConditionDriver for AccountAge {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        if p.days <= 0 {
            return Err("days must be positive".into());
        }
        Ok(json!({ "days": p.days }))
    }

    async fn evaluate(
        &self,
        facts: &dyn FactSource,
        _user_id: &str,
        params: &Value,
    ) -> Result<ConditionProgress, DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        let evidence = json!({ "days": p.days });
        match facts.fact(facts::ACCOUNT_AGE_DAYS, &evidence).await? {
            FactValue::Count(n) => Ok(ConditionProgress::count(n, p.days, evidence)),
            FactValue::Flag(v) => Ok(ConditionProgress::count(i64::from(v), p.days, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(p.days, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &AccountAge }
}
