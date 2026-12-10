//! 条件驱动：邀请 N 个用户（原子条件：可选「被邀人绑定指定平台集合」）。

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::framework::{
    facts, CatalogSource, ConditionDriver, ConditionProgress, DriverError, DriverManifest,
    FactSource, FactValue, FieldInput, FieldSpec,
};

const MAX_PROVIDERS: usize = 32;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    count: i64,
    /// 集合参数：每个受邀人须绑定全部所选平台（一条件 = 一个原子谓词）。
    #[serde(default)]
    providers: Vec<String>,
    /// 旧单值形态（兼容存量行）。
    #[serde(default)]
    provider: Option<String>,
}

static FIELDS: &[FieldSpec] = &[
    FieldSpec::new("count", "marketing.field.count", FieldInput::Integer)
        .min(1)
        .default_int(1),
    FieldSpec::new(
        "providers",
        "marketing.field.invite_provider",
        FieldInput::MultiSelect,
    )
    .options("providers")
    .optional(),
];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "invite_count",
    label_key: "marketing.driver.invite_count",
    fields: FIELDS,
};

pub struct InviteCount;

#[async_trait]
impl ConditionDriver for InviteCount {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        if p.count <= 0 {
            return Err("count must be positive".into());
        }
        let mut providers: Vec<String> = Vec::new();
        for raw in p.providers.iter().chain(p.provider.iter()) {
            let v = raw.trim().to_ascii_lowercase();
            if v.is_empty() {
                continue;
            }
            if v.chars().count() > 64 {
                return Err("provider must be 1..=64 chars".into());
            }
            if !providers.contains(&v) {
                providers.push(v);
            }
        }
        if providers.len() > MAX_PROVIDERS {
            return Err(format!("at most {MAX_PROVIDERS} providers"));
        }
        Ok(json!({ "count": p.count, "providers": providers }))
    }

    async fn validate_refs(
        &self,
        catalog: &dyn CatalogSource,
        params: &Value,
    ) -> Result<(), DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        for provider in p.providers.iter().chain(p.provider.iter()) {
            if !catalog.contains("provider", provider).await? {
                return Err(DriverError::new(
                    "invalid_reward_config",
                    422,
                    format!("provider '{provider}' is not configured or disabled"),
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
        let mut providers: Vec<String> = Vec::new();
        for raw in p.providers.iter().chain(p.provider.iter()) {
            let v = raw.trim().to_ascii_lowercase();
            if !v.is_empty() && !providers.contains(&v) {
                providers.push(v);
            }
        }
        let evidence = json!({ "count": p.count, "providers": providers });
        let args = json!({ "providers": providers });
        match facts.fact(facts::INVITEE_COUNT, &args).await? {
            FactValue::Count(n) => Ok(ConditionProgress::count(n, p.count, evidence)),
            FactValue::Flag(v) => Ok(ConditionProgress::count(i64::from(v), p.count, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(p.count, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &InviteCount }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_keeps_provider_set_and_accepts_legacy_singleton() {
        let driver = InviteCount;
        let parsed = driver
            .parse(&json!({ "count": 1, "providers": ["GitHub", "google", "github"] }))
            .unwrap();
        assert_eq!(
            parsed,
            json!({ "count": 1, "providers": ["github", "google"] })
        );

        let legacy = driver
            .parse(&json!({ "count": 2, "provider": "GitHub" }))
            .unwrap();
        assert_eq!(legacy, json!({ "count": 2, "providers": ["github"] }));
    }
}
