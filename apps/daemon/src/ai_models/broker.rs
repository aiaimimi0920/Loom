//! Public relay chat entrypoints, explicit 2-step dual-route execution, and `ModelCompletionProvider` adapter.
use std::sync::RwLockReadGuard;
use std::time::{Duration, Instant};

use loom_capability_runtime::{ModelCompletionProvider, ModelCompletionRequest};
use serde_json::{json, Value};

use super::external;
use super::settings::{CapabilityModelBinding, Configuration, Local, Mode, RouteTarget};
use super::{ModelCenter, ModelError};
use crate::ai_gateway::{
    AiChatCompletionOutcome, AiGatewayRelayError, AiGatewayService, SharedAiGateway,
};

pub(crate) fn chat(
    gateway: &dyn AiGatewayService,
    payload: Value,
    mode: Option<&str>,
) -> Result<(AiChatCompletionOutcome, &'static str), AiGatewayRelayError> {
    match gateway.model_center() {
        Some(center) => center.chat_for_plugin(gateway, payload, mode, None),
        None => gateway
            .chat_completion(payload)
            .map(|result| (result, "gateway")),
    }
}

pub(super) fn try_capability_binding(
    center: &ModelCenter,
    gateway: &dyn AiGatewayService,
    payload: &mut Value,
    binding: CapabilityModelBinding,
    requested: Option<&str>,
    current: RwLockReadGuard<'_, Configuration>,
) -> Option<Result<(AiChatCompletionOutcome, &'static str), AiGatewayRelayError>> {
    match binding {
        CapabilityModelBinding::Managed { model } if requested != Some("gateway") => {
            let target = Local::Managed { model: Some(model) };
            let legacy = current.legacy_token.clone();
            Some(
                center
                    .local_chat_target(payload, &target, legacy, current, Duration::from_secs(60))
                    .map(|res| (res, "local")),
            )
        }
        CapabilityModelBinding::External { origin, model } if requested != Some("gateway") => {
            let resolved_origin = origin.unwrap_or_else(|| match &current.settings.local {
                Local::External { origin, .. } => origin.clone(),
                Local::Managed { .. } => "http://127.0.0.1:11434".to_owned(),
            });
            let target = Local::External {
                origin: resolved_origin,
                model,
            };
            let legacy = current.legacy_token.clone();
            Some(
                center
                    .local_chat_target(payload, &target, legacy, current, Duration::from_secs(60))
                    .map(|res| (res, "local")),
            )
        }
        CapabilityModelBinding::Gateway { model }
            if requested != Some("local")
                && (current.settings.mode != Mode::Local
                    || current.settings.primary_route.is_some()) =>
        {
            if let (Some(model), Some(obj)) = (model, payload.as_object_mut()) {
                obj.insert("model".into(), json!(model));
            }
            drop(current);
            Some(
                gateway
                    .chat_completion_limited(payload.clone(), Some(Duration::from_secs(60)))
                    .map(|res| (res, "gateway")),
            )
        }
        CapabilityModelBinding::Gateway2 { model }
            if requested != Some("local")
                && (current.settings.mode != Mode::Local
                    || current.settings.primary_route.is_some()) =>
        {
            if let (Some(model), Some(obj)) = (model, payload.as_object_mut()) {
                obj.insert("model".into(), json!(model));
            }
            drop(current);
            Some(
                external::chat_secondary(
                    center,
                    payload.clone(),
                    Some(Duration::from_secs(60)),
                    false,
                )
                .map(|res| (res, "gateway2")),
            )
        }
        _ => None,
    }
}

pub(super) fn execute_dual_route(
    center: &ModelCenter,
    gateway: &dyn AiGatewayService,
    payload: Value,
    primary: RouteTarget,
    requested: Option<&str>,
    current: RwLockReadGuard<'_, Configuration>,
) -> Result<(AiChatCompletionOutcome, &'static str), AiGatewayRelayError> {
    let fallback = current.settings.fallback_route.filter(|f| *f != primary);
    let local_epoch = current.local_epoch;
    let deadline = Instant::now() + Duration::from_secs(60);

    let strict_local = requested == Some("local");
    let run_step = |step: RouteTarget,
                    current: RwLockReadGuard<'_, Configuration>,
                    step_budget: Duration|
     -> Result<(AiChatCompletionOutcome, &'static str), AiGatewayRelayError> {
        if step == RouteTarget::LocalGguf {
            let local_target = current.settings.local.clone();
            let legacy = current.legacy_token.clone();
            return center
                .local_chat_target(&payload, &local_target, legacy, current, step_budget)
                .map(|res| (res, "local"));
        }
        drop(current);
        match step {
            RouteTarget::LocalGguf => unreachable!("local route handled with its settings guard"),
            RouteTarget::Gateway1 => {
                let result = if strict_local {
                    gateway.chat_completion_loopback(payload.clone(), step_budget)
                } else {
                    gateway.chat_completion_limited(payload.clone(), Some(step_budget))
                };
                result.and_then(|res| {
                    if res.content.trim().is_empty() {
                        Err(ModelError::Unavailable("gateway assistant content is empty").into())
                    } else {
                        Ok((res, "gateway"))
                    }
                })
            }
            RouteTarget::Gateway2 => {
                external::chat_secondary(center, payload.clone(), Some(step_budget), strict_local)
                    .map(|res| (res, "gateway2"))
            }
        }
    };

    let primary_budget = Duration::from_secs(if fallback.is_some() { 35 } else { 60 });
    match run_step(primary, current, primary_budget) {
        Ok(outcome) => Ok(outcome),
        Err(first_err) => {
            let Some(second) = fallback else {
                return Err(first_err);
            };
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(25));
            let current = center.configuration.read().map_err(ModelError::from)?;
            // A second attempt is a fresh admission, not permission inherited
            // from the primary request before the operator switched offline.
            if remaining.is_zero()
                || center
                    .shutting_down
                    .load(std::sync::atomic::Ordering::Acquire)
                || (second != RouteTarget::LocalGguf
                    && (current.settings.mode == Mode::Local || current.local_epoch != local_epoch))
            {
                return Err(first_err);
            }
            run_step(second, current, remaining)
        }
    }
}

pub(crate) fn test_endpoint_chat(
    gateway: &dyn AiGatewayService,
    mut payload: Value,
    mode: Option<&str>,
    channel: Option<&str>,
    explicit_model: Option<&str>,
) -> Result<(AiChatCompletionOutcome, &'static str), AiGatewayRelayError> {
    if let Some(model) = explicit_model {
        payload["model"] = json!(model);
    }
    match channel {
        Some("gateway1") => gateway
            .chat_completion_limited(payload, Some(Duration::from_secs(30)))
            .map(|res| (res, "gateway")),
        Some("gateway2") => {
            let Some(center) = gateway.model_center() else {
                return Err(AiGatewayRelayError::NotConfigured);
            };
            external::chat_secondary(center, payload, Some(Duration::from_secs(30)), false)
                .map(|res| (res, "gateway2"))
        }
        Some("local_gguf") => {
            let Some(center) = gateway.model_center() else {
                return Err(ModelError::Unavailable("AI model management is unavailable").into());
            };
            let current = center.configuration.read().map_err(ModelError::from)?;
            let target = match explicit_model {
                Some(m) => Local::Managed {
                    model: Some(m.to_owned()),
                },
                None => current.settings.local.clone(),
            };
            let legacy = current.legacy_token.clone();
            center
                .local_chat_target(&payload, &target, legacy, current, Duration::from_secs(60))
                .map(|res| (res, "local"))
        }
        _ => chat(gateway, payload, mode),
    }
}

pub(super) fn prefers_gateway_batching(
    center: &ModelCenter,
    gateway: &dyn AiGatewayService,
    requested: Option<&str>,
    plugin_id: Option<&str>,
) -> bool {
    if requested == Some("local") {
        return false;
    }
    if requested == Some("gateway") {
        return true;
    }
    let Ok(current) = center.configuration.read() else {
        return false;
    };
    if let Some(binding) = plugin_id.and_then(|id| current.settings.capability_models.get(id)) {
        return match binding {
            CapabilityModelBinding::Managed { .. } | CapabilityModelBinding::External { .. } => {
                false
            }
            CapabilityModelBinding::Gateway { .. } | CapabilityModelBinding::Gateway2 { .. } => {
                current.settings.mode != Mode::Local || current.settings.primary_route.is_some()
            }
        };
    }
    if let Some(primary) = current.settings.primary_route {
        return match primary {
            RouteTarget::Gateway1 | RouteTarget::Gateway2 => true,
            RouteTarget::LocalGguf => {
                !center.local_ready(&current.settings.local)
                    && matches!(
                        current.settings.fallback_route,
                        Some(RouteTarget::Gateway1 | RouteTarget::Gateway2)
                    )
            }
        };
    }
    match current.settings.mode {
        Mode::Local => false,
        Mode::Gateway => true,
        Mode::Auto => !center.local_ready(&current.settings.local) && gateway.status().configured,
    }
}

pub(super) fn relay_error_message(error: AiGatewayRelayError) -> String {
    match error {
        AiGatewayRelayError::Local(err) => err.to_string(),
        AiGatewayRelayError::NotConfigured => "AI Gateway is not configured".into(),
        _ => "AI completion failed".into(),
    }
}

pub(crate) struct BrokerProvider(pub SharedAiGateway);

impl ModelCompletionProvider for BrokerProvider {
    fn begin_invocation(&self, plugin_id: &str, command_id: &str, input: &Value) {
        if let Some(center) = self.0.model_center() {
            center.batches.begin(plugin_id, command_id, input);
        }
    }

    fn end_invocation(&self, plugin_id: &str) {
        if let Some(center) = self.0.model_center() {
            center.batches.end(plugin_id);
        }
    }

    fn complete(&self, request: ModelCompletionRequest) -> Result<String, String> {
        let plugin_id = request.plugin_id;
        if let Some(center) = self.0.model_center() {
            if let Some(batched) = center.batches.try_complete_batched(
                center,
                self.0.as_ref(),
                plugin_id.as_deref(),
                &request.user,
                request.provider_mode.as_deref(),
            ) {
                return batched;
            }
        }
        let response_schema = request.response_schema;
        let mut payload = json!({
            "messages": [
                {"role":"system","content":request.system},
                {"role":"user","content":request.user}
            ]
        });
        if let Some(ref schema) = response_schema {
            payload["response_format"] = json!({
                "type":"json_schema", "json_schema":{"name":"response","strict":true,"schema":schema}
            });
        }
        let outcome = match self.0.model_center() {
            Some(center) => center.chat_for_plugin(
                self.0.as_ref(),
                payload,
                Some(request.provider_mode.as_deref().unwrap_or("auto")),
                plugin_id.as_deref(),
            ),
            None => self
                .0
                .chat_completion(payload)
                .map(|result| (result, "gateway")),
        };
        outcome
            .map(|(outcome, _)| match &response_schema {
                Some(schema) => normalize_structured_output(&outcome.content, schema),
                None => outcome.content,
            })
            .map_err(|error| {
                eprintln!(
                    "loom model-broker completion failed (plugin={}): {error}",
                    plugin_id.as_deref().unwrap_or("unknown")
                );
                relay_error_message(error)
            })
    }
}

pub(super) fn strip_think_and_fences(raw: &str) -> String {
    let mut text = raw.trim().to_owned();
    while let Some(start) = text.find("<think>") {
        if let Some(end_rel) = text[start + 7..].find("</think>") {
            let after = text[start + 7 + end_rel + 8..].trim_start();
            text = format!("{}{}", &text[..start], after);
        } else {
            break;
        }
    }
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let body = match rest.find('\n') {
            Some(nl) => &rest[nl + 1..],
            None => rest,
        };
        if let Some(end_fence) = body.rfind("```") {
            return body[..end_fence].trim().to_owned();
        }
    }
    trimmed.to_owned()
}

fn normalize_structured_output(raw: &str, schema: &Value) -> String {
    let schema_type = schema.get("type").and_then(Value::as_str);
    if !matches!(schema_type, Some("object" | "array")) {
        return raw.to_owned();
    }
    let cleaned = strip_think_and_fences(raw);
    let parsed = serde_json::from_str::<Value>(&cleaned).ok().or_else(|| {
        let (open, close) = if schema_type == Some("array") {
            ('[', ']')
        } else {
            ('{', '}')
        };
        let start = cleaned.find(open)?;
        let end = cleaned.rfind(close)?;
        (end > start)
            .then(|| serde_json::from_str::<Value>(&cleaned[start..=end]).ok())
            .flatten()
    });
    let Some(mut val) = parsed else {
        return cleaned;
    };

    // Normalize minor LLM tuple quirks for single-paragraph translation schemas (`[[id, text]]`).
    if let Some(expected_id) = schema
        .pointer("/properties/translations/prefixItems/0/prefixItems/0/const")
        .and_then(Value::as_u64)
    {
        if let Some(arr) = val.get_mut("translations").and_then(Value::as_array_mut) {
            if arr.len() == 1 {
                let normalized_entry = match &arr[0] {
                    Value::String(s) => Some(json!([expected_id, s])),
                    Value::Array(pair) if pair.len() == 2 => {
                        pair[1].as_str().map(|text| json!([expected_id, text]))
                    }
                    Value::Object(obj) => obj
                        .get("text")
                        .or_else(|| obj.get("translatedText"))
                        .or_else(|| obj.get("translation"))
                        .and_then(Value::as_str)
                        .map(|text| json!([expected_id, text])),
                    _ => None,
                };
                if let Some(fixed) = normalized_entry {
                    arr[0] = fixed;
                }
            }
        }
    }

    serde_json::to_string(&val).unwrap_or(cleaned)
}
