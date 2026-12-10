//! 门槛驱动：窗口内成功调用数达到阈值(活跃度)。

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
    calls: i64,
    window_days: i64,
}

static FIELDS: &[FieldSpec] = &[
    FieldSpec::new("calls", "marketing.field.calls", FieldInput::Integer)
        .min(1)
        .default_int(1),
    FieldSpec::new(
        "window_days",
        "marketing.field.window_days",
        FieldInput::Integer,
    )
    .min(1)
    .default_int(30),
];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "activity",
    label_key: "marketing.gate.activity",
    fields: FIELDS,
};

pub struct Activity;

#[async_trait]
impl ConditionDriver for Activity {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        if p.calls <= 0 {
            return Err("calls must be positive".into());
        }
        if p.window_days <= 0 {
            return Err("window_days must be positive".into());
        }
        Ok(json!({ "calls": p.calls, "window_days": p.window_days }))
    }

    async fn evaluate(
        &self,
        facts: &dyn FactSource,
        _user_id: &str,
        params: &Value,
    ) -> Result<ConditionProgress, DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        let evidence = json!({ "calls": p.calls, "window_days": p.window_days });
        let args = json!({ "window_days": p.window_days });
        match facts.fact(facts::CALLS_IN_WINDOW, &args).await? {
            FactValue::Count(n) => Ok(ConditionProgress::count(n, p.calls, evidence)),
            FactValue::Flag(v) => Ok(ConditionProgress::count(i64::from(v), p.calls, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(p.calls, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &Activity }
}
