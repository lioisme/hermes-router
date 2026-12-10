//! WO-164 令⑦:隐私政策/服务条款。
//!
//! 两页默认停用;内容 = `system_settings` 的语言 JSON 映射(`{zh,en,ja,ko,pt}`),
//! 缺失语言回落中文。公开面只读启用页;管理面读/写启用开关与内容映射。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::auth::AdminContext;
use crate::BusinessState;
use hermes_router_platform::db::settings;
use hermes_router_platform::error::{ApiError, ERROR_TYPE_INVALID_REQUEST};

const KINDS: [&str; 2] = ["privacy", "terms"];

#[derive(Debug, Deserialize)]
pub struct LegalQuery {
    #[serde(default)]
    lang: Option<String>,
}

fn disabled() -> crate::GatewayError {
    crate::GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("legal page is disabled", ERROR_TYPE_INVALID_REQUEST)
            .with_code("legal_not_enabled"),
    )
}

fn content_map(raw: &str) -> Map<String, Value> {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn pick_lang<'a>(map: &'a Map<String, Value>, lang: &str) -> (String, &'a str) {
    let valid = settings::LEGAL_CONTENT_LANGS.contains(&lang);
    let chosen = if valid { lang } else { "zh" };
    let text = map
        .get(chosen)
        .and_then(Value::as_str)
        .or_else(|| map.get("zh").and_then(Value::as_str))
        .unwrap_or("");
    (chosen.to_string(), text)
}

pub async fn public_legal(
    State(app): State<BusinessState>,
    Path(kind): Path<String>,
    Query(q): Query<LegalQuery>,
) -> Result<Json<Value>, crate::GatewayError> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(crate::GatewayError::admin_not_found());
    }
    if !settings::legal_enabled(&app.pool, &kind).await? {
        return Err(disabled());
    }
    let raw = settings::legal_content_raw(&app.pool, &kind).await?;
    let map = content_map(&raw);
    let lang = q.lang.unwrap_or_else(|| "zh".into());
    let (lang, content) = pick_lang(&map, &lang);
    Ok(Json(json!({
        "kind": kind,
        "lang": lang,
        "content": content,
    })))
}

async fn admin_payload(app: &BusinessState) -> Result<Value, crate::GatewayError> {
    let privacy_enabled = settings::legal_enabled(&app.pool, "privacy").await?;
    let terms_enabled = settings::legal_enabled(&app.pool, "terms").await?;
    let privacy = content_map(&settings::legal_content_raw(&app.pool, "privacy").await?);
    let terms = content_map(&settings::legal_content_raw(&app.pool, "terms").await?);
    Ok(json!({
        "privacy": { "enabled": privacy_enabled, "content": privacy },
        "terms": { "enabled": terms_enabled, "content": terms },
    }))
}

pub async fn admin_legal_get(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, crate::GatewayError> {
    Ok(Json(admin_payload(&app).await?))
}

#[derive(Debug, Deserialize)]
pub struct LegalUpdate {
    #[serde(default)]
    privacy_enabled: Option<bool>,
    #[serde(default)]
    terms_enabled: Option<bool>,
    #[serde(default)]
    privacy_content: Option<Map<String, Value>>,
    #[serde(default)]
    terms_content: Option<Map<String, Value>>,
}

fn validate_content(map: &Map<String, Value>) -> Result<String, crate::GatewayError> {
    for (lang, value) in map {
        if !settings::LEGAL_CONTENT_LANGS.contains(&lang.as_str()) {
            return Err(
                crate::GatewayError::bad_request("unsupported legal content language")
                    .with_code("invalid_request"),
            );
        }
        let Some(text) = value.as_str() else {
            return Err(
                crate::GatewayError::bad_request("legal content must be a string")
                    .with_code("invalid_request"),
            );
        };
        if text.chars().count() > settings::LEGAL_CONTENT_MAX_CHARS {
            return Err(
                crate::GatewayError::bad_request("legal content is too long")
                    .with_code("invalid_request"),
            );
        }
    }
    Ok(Value::Object(map.clone()).to_string())
}

pub async fn admin_legal_update(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<LegalUpdate>,
) -> Result<Json<Value>, crate::GatewayError> {
    if let Some(en) = body.privacy_enabled {
        if en {
            let current = content_map(&settings::legal_content_raw(&app.pool, "privacy").await?);
            let next = body.privacy_content.clone().unwrap_or(current);
            if next
                .get("zh")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                return Err(crate::GatewayError::bad_request(
                    "privacy content (zh) is required before enabling",
                )
                .with_code("invalid_request"));
            }
        }
        settings::set(
            &app.pool,
            settings::KEY_LEGAL_PRIVACY_ENABLED,
            if en { "true" } else { "false" },
        )
        .await?;
    }
    if let Some(en) = body.terms_enabled {
        if en {
            let current = content_map(&settings::legal_content_raw(&app.pool, "terms").await?);
            let next = body.terms_content.clone().unwrap_or(current);
            if next
                .get("zh")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                return Err(crate::GatewayError::bad_request(
                    "terms content (zh) is required before enabling",
                )
                .with_code("invalid_request"));
            }
        }
        settings::set(
            &app.pool,
            settings::KEY_LEGAL_TERMS_ENABLED,
            if en { "true" } else { "false" },
        )
        .await?;
    }
    if let Some(map) = body.privacy_content.as_ref() {
        let raw = validate_content(map)?;
        settings::set(&app.pool, settings::KEY_LEGAL_PRIVACY_CONTENT, &raw).await?;
    }
    if let Some(map) = body.terms_content.as_ref() {
        let raw = validate_content(map)?;
        settings::set(&app.pool, settings::KEY_LEGAL_TERMS_CONTENT, &raw).await?;
    }
    Ok(Json(admin_payload(&app).await?))
}
