//! Bounded, persisted protocol capability cache and resilient Gateway chat execution.
//!
//! Remembers `(origin, model)` pairs that reject OpenAI `response_format: { type: "json_schema" }`
//! with HTTP 400/422 (or upstream schema errors), avoiding repeated 400 probes across requests and restarts.
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use loom_gateway::{GatewayClient, GatewayError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai_gateway::AiChatCompletionOutcome;

const CACHE_FILE: &str = "ai-gateway-protocol-cache.json";
const MAX_ENTRIES: usize = 256;
const MAX_CACHE_BYTES: usize = 65_536;

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PersistedProtocolCache {
    #[serde(default)]
    plain_json_models: Vec<String>,
}

pub(crate) struct GatewayProtocolCache {
    path: PathBuf,
    plain_json_keys: Mutex<VecDeque<String>>,
}

impl GatewayProtocolCache {
    pub fn load(root: &Path) -> Self {
        let path = root.join("settings").join(CACHE_FILE);
        let entries = fs::read(&path)
            .ok()
            .filter(|bytes| bytes.len() <= MAX_CACHE_BYTES)
            .and_then(|bytes| serde_json::from_slice::<PersistedProtocolCache>(&bytes).ok())
            .map(|parsed| {
                let mut deque = VecDeque::new();
                for item in parsed.plain_json_models {
                    let trimmed = item.trim();
                    if !trimmed.is_empty()
                        && trimmed.len() <= 768
                        && !deque.iter().any(|k| k == trimmed)
                    {
                        deque.push_back(trimmed.to_owned());
                        if deque.len() >= MAX_ENTRIES {
                            break;
                        }
                    }
                }
                deque
            })
            .unwrap_or_default();
        Self {
            path,
            plain_json_keys: Mutex::new(entries),
        }
    }

    pub fn prefers_plain_json(&self, base_url: &str, model: &str) -> bool {
        let Some(key) = cache_key(base_url, model) else {
            return false;
        };
        self.plain_json_keys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|existing| existing == &key)
    }

    pub fn record_plain_json_only(&self, base_url: &str, model: &str) {
        let Some(key) = cache_key(base_url, model) else {
            return;
        };
        let snapshot = {
            let mut guard = self
                .plain_json_keys
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(pos) = guard.iter().position(|existing| existing == &key) {
                guard.remove(pos);
                guard.push_back(key);
                return;
            }
            if guard.len() >= MAX_ENTRIES {
                guard.pop_front();
            }
            guard.push_back(key);
            PersistedProtocolCache {
                plain_json_models: guard.iter().cloned().collect(),
            }
        };
        let _ = crate::write_json_atomically(&self.path, &snapshot);
    }
}

fn cache_key(base_url: &str, model: &str) -> Option<String> {
    let origin = base_url.trim().trim_end_matches('/').to_ascii_lowercase();
    let model_id = model.trim().to_ascii_lowercase();
    if origin.is_empty() || model_id.is_empty() || origin.len() + model_id.len() > 760 {
        return None;
    }
    Some(format!("{origin}|{model_id}"))
}

fn schema_uses_draft2020_tuple(payload: &serde_json::Map<String, Value>) -> bool {
    payload
        .get("response_format")
        .and_then(|rf| rf.pointer("/json_schema/schema"))
        .is_some_and(contains_prefix_items)
}

fn contains_prefix_items(node: &Value) -> bool {
    match node {
        Value::Object(map) => {
            map.contains_key("prefixItems") || map.values().any(contains_prefix_items)
        }
        Value::Array(items) => items.iter().any(contains_prefix_items),
        _ => false,
    }
}

fn strip_schema_to_plain_json(payload: &mut serde_json::Map<String, Value>) {
    payload.remove("response_format");
    if let Some(first_msg) = payload
        .get_mut("messages")
        .and_then(Value::as_array_mut)
        .and_then(|arr| arr.first_mut())
    {
        if let Some(existing) = first_msg.get("content").and_then(Value::as_str) {
            first_msg["content"] = json!(format!(
                "{existing}\n\nRespond ONLY with a valid JSON value matching the requested structure; do not include markdown code fences or extra prose."
            ));
        }
    }
}

fn should_retry_without_schema(err: &GatewayError) -> bool {
    match err {
        GatewayError::HttpStatus {
            status, message, ..
        } => {
            if matches!(*status, 400 | 422) {
                return true;
            }
            if matches!(*status, 500 | 502) {
                let lower = message.to_ascii_lowercase();
                return lower.contains("response_format")
                    || lower.contains("json_schema")
                    || lower.contains("schema")
                    || lower.contains("prefixitems")
                    || lower.contains("invalid_request");
            }
            false
        }
        _ => false,
    }
}

pub(crate) fn extract_assistant_content(response: &Value) -> String {
    if let Some(msg_content) = response.pointer("/choices/0/message/content") {
        match msg_content {
            Value::String(text) => return text.clone(),
            Value::Array(parts) => {
                let joined: String = parts
                    .iter()
                    .filter_map(|p| p.as_str().or_else(|| p.get("text").and_then(Value::as_str)))
                    .collect();
                if !joined.is_empty() {
                    return joined;
                }
            }
            _ => {}
        }
    }
    response
        .pointer("/choices/0/text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

pub(crate) fn send_gateway_chat(
    client: &GatewayClient,
    base_url: &str,
    cache: Option<&GatewayProtocolCache>,
    mut payload: serde_json::Map<String, Value>,
    model: &str,
    limit: Option<Duration>,
) -> Result<AiChatCompletionOutcome, GatewayError> {
    if payload.contains_key("response_format")
        && (schema_uses_draft2020_tuple(&payload)
            || cache.is_some_and(|c| c.prefers_plain_json(base_url, model)))
    {
        strip_schema_to_plain_json(&mut payload);
    }

    let (response, request_id) =
        match client.chat_completion_with_limit(&Value::Object(payload.clone()), limit) {
            Ok(ok) => ok,
            Err(err)
                if payload.contains_key("response_format") && should_retry_without_schema(&err) =>
            {
                if let Some(c) = cache {
                    c.record_plain_json_only(base_url, model);
                }
                strip_schema_to_plain_json(&mut payload);
                client.chat_completion_with_limit(&Value::Object(payload), limit)?
            }
            Err(err) => return Err(err),
        };
    let resolved_model = response
        .get("model")
        .and_then(Value::as_str)
        .filter(|v| !v.trim().is_empty())
        .unwrap_or(model)
        .to_owned();
    let content = extract_assistant_content(&response);
    Ok(AiChatCompletionOutcome {
        response,
        model: resolved_model,
        content,
        request_id,
    })
}
