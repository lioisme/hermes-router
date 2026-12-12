//! 条件驱动：为指定 GitHub 仓库点 Star(原子条件:一个 repo 一条;多仓库 = 多条)。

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
    repo: String,
}

static FIELDS: &[FieldSpec] = &[FieldSpec::new(
    "repo",
    "marketing.field.repo",
    FieldInput::Text,
)];

static MANIFEST: DriverManifest = DriverManifest {
    kind: "github_star",
    label_key: "marketing.driver.github_star",
    fields: FIELDS,
};

pub struct GithubStar;

#[async_trait]
impl ConditionDriver for GithubStar {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn ui_action(&self) -> Option<&'static str> {
        Some("binding_token")
    }

    fn parse(&self, params: &Value) -> Result<Value, String> {
        let p: Params = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
        let repo = p.repo.trim().to_string();
        let mut parts = repo.split('/');
        let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err("repo must be owner/name".into());
        };
        if owner.is_empty()
            || name.is_empty()
            || owner.chars().count() > 64
            || name.chars().count() > 64
        {
            return Err("repo must be owner/name (1..=64 each)".into());
        }
        Ok(json!({ "repo": repo }))
    }

    async fn evaluate(
        &self,
        facts: &dyn FactSource,
        _user_id: &str,
        params: &Value,
    ) -> Result<ConditionProgress, DriverError> {
        let p: Params = serde_json::from_value(params.clone())
            .map_err(|e| DriverError::new("invalid_reward_config", 422, e.to_string()))?;
        let evidence = json!({ "repo": p.repo });
        match facts.fact(facts::GITHUB_STAR, &evidence).await? {
            FactValue::Flag(v) => Ok(ConditionProgress::flag(v, evidence)),
            FactValue::Count(n) => Ok(ConditionProgress::flag(n > 0, evidence)),
            FactValue::Unknown => Ok(ConditionProgress::unknown(1, evidence)),
        }
    }
}

inventory::submit! {
    crate::framework::ConditionDriverRegistration { driver: &GithubStar }
}
