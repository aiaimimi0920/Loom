//! Bounded chat for explicitly approved image context; no streaming, retries or tool calls.
use super::{input, png::Budget, remaining, MAX_PNG_BYTES};
use crate::{GatewayClient, GatewayError, GatewayResult};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const MAX_REPLY: usize = 256 * 1024;
const MAX_CONTENT: usize = 64 * 1024;

pub struct GatewayPolishRequest {
    pub model: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub images: Vec<Vec<u8>>,
}

pub struct GatewayPolishResponse {
    pub model: String,
    pub content: String,
}

impl GatewayClient {
    pub fn polish_multimodal_guarded(
        &self,
        req: GatewayPolishRequest,
        timeout: Duration,
        keep_authorized: impl FnOnce() -> bool,
    ) -> GatewayResult<GatewayPolishResponse> {
        if !(Duration::from_millis(1)..=Duration::from_secs(90)).contains(&timeout)
            || !input::valid_model(&req.model)
            || req.images.len() > 6
            || [&req.system_prompt, &req.user_prompt]
                .into_iter()
                .any(|text| text.trim().is_empty() || text.len() > 8192 || text.contains('\0'))
        {
            return Err(GatewayError::InvalidImageRequest("invalid polish request"));
        }
        let deadline = Instant::now() + timeout;
        let mut payload = json!({
            "model":req.model, "stream":false, "temperature":0.2, "max_tokens":1400,
            "messages":[{"role":"system","content":req.system_prompt},{"role":"user"}]
        });
        let mut content = vec![json!({"type":"text","text":req.user_prompt})];
        let mut budget = Budget::new(MAX_PNG_BYTES);
        for image in req.images {
            remaining(deadline)?;
            let raster = budget
                .normalize(&image, false)
                .map_err(GatewayError::InvalidImageRequest)?;
            let mut url = String::from("data:image/png;base64,");
            STANDARD.encode_string(&raster.png, &mut url);
            let mut part = json!({"type":"image_url","image_url":{}});
            part["image_url"]["url"] = Value::String(url);
            content.push(part);
        }
        payload["messages"][1]["content"] = Value::Array(content);
        let bytes = serde_json::to_vec(&payload)?;
        drop(payload);
        let (body, _) = self.post_guarded(
            self.chat_url.clone(),
            bytes,
            deadline,
            MAX_REPLY,
            keep_authorized,
        )?;
        let content = parse(&body)?;
        remaining(deadline)?;
        Ok(GatewayPolishResponse {
            model: req.model,
            content,
        })
    }
}

fn parse(body: &[u8]) -> GatewayResult<String> {
    let invalid = || GatewayError::MalformedResponse("invalid polish response".into());
    let reply: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    let choice = &reply["choices"][0];
    let message = &choice["message"];
    if !reply["error"].is_null()
        || !message["refusal"].is_null()
        || !message["tool_calls"].is_null()
        || (!message["role"].is_null() && message["role"] != "assistant")
        || (!choice["finish_reason"].is_null() && choice["finish_reason"] != "stop")
    {
        return Err(invalid());
    }
    let text = match &message["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
            let mut text = String::new();
            for part in parts {
                if !matches!(part["type"].as_str(), Some("text" | "output_text")) {
                    return Err(invalid());
                }
                text.push_str(part["text"].as_str().ok_or_else(invalid)?);
            }
            text
        }
        _ => return Err(invalid()),
    };
    if text.trim().is_empty() || text.len() > MAX_CONTENT || text.contains('\0') {
        return Err(invalid());
    }
    Ok(text)
}

#[cfg(test)]
#[test]
fn rejects_refusal_truncation_empty_and_overlong_content() {
    for message in [
        json!({"content":" "}),
        json!({"content":"x","refusal":"private"}),
        json!({"content":[{"type":"text","text":"x"},{"type":"refusal","refusal":"private"}]}),
        json!({"content":"x".repeat(MAX_CONTENT+1)}),
    ] {
        let body = json!({"choices":[{"message":message}]});
        assert!(parse(body.to_string().as_bytes()).is_err());
    }
    let mut reply = json!({"choices":[{"message":{"content":"ok"}}]});
    assert_eq!(parse(reply.to_string().as_bytes()).unwrap(), "ok");
    reply["choices"][0]["finish_reason"] = json!("length");
    assert!(parse(reply.to_string().as_bytes()).is_err());
}
