//! Candidate-scoped guardrail evaluation and append-only audit logging.
//!
//! Policies are read only for the provider instance being attempted. A hit is a
//! route-level requirement refusal by that upstream candidate, never a global
//! pre-route rejection of the caller. Logs carry finding metadata only.

use futures::StreamExt;
use hermes_core_drivers::wire::StreamHandle;
use hermes_core_guardrail::{
    evaluate_policies, Action, CompiledPolicy, Finding, PolicySpec, Stage,
};
use hermes_router_db::Pool;
use serde_json::{json, Value};
use std::time::Instant;

use crate::db::guardrail::{self, GuardrailPolicyRow};
use crate::db::guardrail_log::{self, NewGuardrailEvent};

#[derive(Debug, Clone)]
pub(crate) struct GuardrailContext {
    pub request_id: String,
    pub attempt_seq: i64,
    pub provider_instance_id: i64,
    pub provider_instance_name: String,
    pub upstream_model_id: i64,
    pub upstream_model_name: String,
}

#[derive(Debug, Clone)]
pub(crate) struct GuardDecision {
    pub blocked: bool,
    pub action: &'static str,
    pub outcome: &'static str,
    pub findings_json: String,
    pub policies_json: String,
    pub detail: String,
}

impl GuardDecision {
    fn clear() -> Self {
        Self {
            blocked: false,
            action: "none",
            outcome: "clear",
            findings_json: "[]".to_string(),
            policies_json: "[]".to_string(),
            detail: String::new(),
        }
    }

    fn error(detail: &str) -> Self {
        Self {
            blocked: true,
            action: "block",
            outcome: "error",
            findings_json: "[]".to_string(),
            policies_json: "[]".to_string(),
            detail: detail.to_string(),
        }
    }
}

struct PolicyEntry {
    id: i64,
    name: String,
    revision: i64,
    compiled: CompiledPolicy,
    has_output: bool,
}

/// Guardrails bound to one provider instance. `None` means no policy is bound
/// and the candidate must not be evaluated, buffered or logged.
pub(crate) struct InstanceGuardrails {
    entries: Vec<PolicyEntry>,
    load_error: Option<String>,
    has_output: bool,
}

impl InstanceGuardrails {
    pub(crate) async fn load(pool: &Pool, instance_id: i64) -> Option<Self> {
        let rows = match guardrail::selected_policies_for_instance(pool, instance_id).await {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(%error, instance_id, "guardrail policy lookup failed");
                return Some(Self {
                    entries: Vec::new(),
                    load_error: Some("policy_lookup_failed".to_string()),
                    has_output: false,
                });
            }
        };
        if rows.is_empty() {
            return None;
        }
        let mut entries = Vec::new();
        let mut load_error = None;
        for row in rows {
            match compile_entry(&row) {
                Ok((entry, has_output)) => entries.push(PolicyEntry {
                    has_output,
                    ..entry
                }),
                Err(reason) => {
                    tracing::error!(
                        policy_id = row.id,
                        reason,
                        "stored guardrail policy invalid; refusing candidate"
                    );
                    load_error = Some(reason.to_string());
                }
            }
        }
        let has_output = entries.iter().any(|entry| entry.has_output);
        Some(Self {
            entries,
            load_error,
            has_output,
        })
    }

    pub(crate) fn needs_output_buffer(&self) -> bool {
        self.has_output
    }

    pub(crate) async fn evaluate(
        &self,
        pool: &Pool,
        ctx: &GuardrailContext,
        stage: Stage,
        text: &str,
    ) -> GuardDecision {
        let started = Instant::now();
        let decision = self.evaluate_sync(stage, text);
        if let Err(error) = guardrail_log::insert_event(
            pool,
            &NewGuardrailEvent {
                request_id: &ctx.request_id,
                attempt_seq: ctx.attempt_seq,
                provider_instance_id: Some(ctx.provider_instance_id),
                provider_instance_name: &ctx.provider_instance_name,
                upstream_model_id: Some(ctx.upstream_model_id),
                upstream_model_name: &ctx.upstream_model_name,
                stage: stage.as_str(),
                action: decision.action,
                outcome: decision.outcome,
                policies_json: &decision.policies_json,
                findings_json: &decision.findings_json,
                detail: &decision.detail,
                elapsed_us: started.elapsed().as_micros().min(i64::MAX as u128) as i64,
                created_at: hermes_core_primitives::time::now_epoch() as i64,
            },
        )
        .await
        {
            tracing::error!(%error, "guardrail audit event write failed");
        }
        decision
    }

    fn evaluate_sync(&self, stage: Stage, text: &str) -> GuardDecision {
        if let Some(reason) = self.load_error.as_deref() {
            return GuardDecision::error(reason);
        }
        let mut findings: Vec<Finding> = Vec::new();
        let mut policy_summaries: Vec<Value> = Vec::new();
        let mut any_audit = false;
        let mut any_block = false;
        for entry in &self.entries {
            let eval = evaluate_policies(std::slice::from_ref(&entry.compiled), text, stage);
            let action = if eval.findings.is_empty() {
                "none"
            } else if eval.action == Action::Block {
                "block"
            } else {
                "audit"
            };
            if eval.action == Action::Block && !eval.findings.is_empty() {
                any_block = true;
            } else if !eval.findings.is_empty() {
                any_audit = true;
            }
            policy_summaries.push(json!({
                "policy_id": entry.id,
                "name": entry.name,
                "revision": entry.revision,
                "action": action,
                "findings": eval.findings,
            }));
            findings.extend(eval.findings);
        }
        if any_block {
            GuardDecision {
                blocked: true,
                action: "block",
                outcome: "block",
                findings_json: serde_json::to_string(&findings).unwrap_or_else(|_| "[]".into()),
                policies_json: serde_json::to_string(&policy_summaries)
                    .unwrap_or_else(|_| "[]".into()),
                detail: "policy_block".to_string(),
            }
        } else if any_audit {
            GuardDecision {
                blocked: false,
                action: "audit",
                outcome: "audit",
                findings_json: serde_json::to_string(&findings).unwrap_or_else(|_| "[]".into()),
                policies_json: serde_json::to_string(&policy_summaries)
                    .unwrap_or_else(|_| "[]".into()),
                detail: String::new(),
            }
        } else {
            GuardDecision {
                policies_json: serde_json::to_string(&policy_summaries)
                    .unwrap_or_else(|_| "[]".into()),
                ..GuardDecision::clear()
            }
        }
    }
}

fn compile_entry(row: &GuardrailPolicyRow) -> Result<(PolicyEntry, bool), &'static str> {
    let spec: PolicySpec =
        serde_json::from_str(&row.config_json).map_err(|_| "invalid_policy_json")?;
    let has_output = spec
        .rules
        .iter()
        .any(|rule| rule.stages.contains(&Stage::Output));
    let compiled = CompiledPolicy::compile(&spec).map_err(|_| "invalid_policy_config")?;
    Ok((
        PolicyEntry {
            id: row.id,
            name: row.name.clone(),
            revision: row.revision,
            compiled,
            has_output,
        },
        has_output,
    ))
}

/// Buffer a stream only when the candidate instance has an output rule, then
/// evaluate the complete body before any byte is committed to the caller.
pub(crate) async fn guard_stream(
    guard: &InstanceGuardrails,
    pool: &Pool,
    ctx: &GuardrailContext,
    handle: StreamHandle,
) -> Result<StreamHandle, GuardDecision> {
    if !guard.needs_output_buffer() {
        return Ok(handle);
    }
    let StreamHandle {
        status,
        body,
        usage,
        upstream_request_id,
        first_content,
        passthrough,
    } = handle;
    let mut body = body;
    let mut items: Vec<Result<bytes::Bytes, hermes_core_drivers::wire::ApiError>> = Vec::new();
    let mut text = String::new();
    while let Some(item) = body.next().await {
        if let Ok(bytes) = &item {
            text.push_str(&String::from_utf8_lossy(bytes));
        }
        items.push(item);
    }
    let decision = guard.evaluate(pool, ctx, Stage::Output, &text).await;
    if decision.blocked {
        return Err(decision);
    }
    Ok(StreamHandle {
        status,
        body: Box::pin(futures::stream::iter(items)),
        usage,
        upstream_request_id,
        first_content,
        passthrough,
    })
}
