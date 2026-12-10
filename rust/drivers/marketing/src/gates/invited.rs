//! 门槛驱动：当前用户是被邀请注册(无参数)。

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::framework::{
    facts, ConditionDriver, ConditionProgress, DriverError, DriverManifest, FactSource, FactValue,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {}

static MANIFEST: DriverManifest = DriverManifest {
    kind: "invited",
    label_key: "marketing.gate.invited",
    fields: &[],
};

pub struct Invited;

#[async_trait]
impl ConditionDriver for Invited {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        if !params.is_null() {
            let _: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        }
        Ok(json!({}))
    }

    async fn evaluate(
        &self,
        facts: &dyn FactSource,
        _user_id: &str,
        _params: &Value,
    ) -> Result<ConditionProgress, DriverError> {
        let evidence = json!({});
        match facts.fact(facts::INVITED, &evidence).await? {
            FactValue::Flag(v) => Ok(ConditionProgress::flag(v, evidence)),
            FactValue::Count(n) => Ok(ConditionProgress::flag(n > 0, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(1, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &Invited }
}
