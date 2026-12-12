//! 条件驱动：向指定提供商实例提交过通过校验的凭证。
//!
//! 实例寻址 = `provider_instances.instance_uid`(`pi_<uuid7>`);旧数值 id 由迁移
//! 一次性换轨,驱动只认 uid(WO-165 令⑤根因修复)。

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
    instance_uid: String,
    #[serde(default)]
    visibility: Option<String>,
}

static VISIBILITY_VALUES: &[&str] = &["public", "private"];

static FIELDS: &[FieldSpec] = &[
    FieldSpec::new(
        "instance_uid",
        "marketing.field.instance",
        FieldInput::Select,
    )
    .options("instances"),
    FieldSpec::new(
        "visibility",
        "marketing.field.visibility",
        FieldInput::Select,
    )
    .values(VISIBILITY_VALUES)
    .optional(),
];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "credential_verified",
    label_key: "marketing.driver.credential_verified",
    fields: FIELDS,
};

pub struct CredentialVerified;

fn normalize_visibility(raw: Option<String>) -> Result<Option<String>, String> {
    match raw.map(|v| v.trim().to_ascii_lowercase()) {
        None => Ok(None),
        Some(v) if v.is_empty() || v == "any" => Ok(None),
        Some(v) if v == "public" || v == "private" => Ok(Some(v)),
        Some(_) => Err("visibility must be public|private".into()),
    }
}

#[async_trait]
impl ConditionDriver for CredentialVerified {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        let instance_uid = p.instance_uid.trim().to_string();
        if instance_uid.is_empty() || instance_uid.chars().count() > 64 {
            return Err("instance_uid must be 1..=64 chars".into());
        }
        let visibility = normalize_visibility(p.visibility)?;
        Ok(json!({
            "instance_uid": instance_uid,
            "visibility": visibility,
        }))
    }

    async fn validate_refs(
        &self,
        catalog: &dyn CatalogSource,
        params: &Value,
    ) -> Result<(), DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        if !catalog.contains("instance", &p.instance_uid).await? {
            return Err(DriverError::new(
                "invalid_reward_config",
                422,
                format!("instance '{}' not found", p.instance_uid),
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
        let evidence = json!({
            "instance_uid": p.instance_uid,
            "visibility": p.visibility,
        });
        match facts.fact(facts::VERIFIED_INSTANCE, &evidence).await? {
            FactValue::Flag(v) => Ok(ConditionProgress::flag(v, evidence)),
            FactValue::Count(n) => Ok(ConditionProgress::flag(n > 0, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(1, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &CredentialVerified }
}
