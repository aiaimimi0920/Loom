//! Request admission and forwarding against one validated Gateway endpoint snapshot.
use std::time::Duration;

use loom_gateway::GatewayOriginKind;
use serde_json::{json, Value};

use super::{AiChatCompletionOutcome, AiGatewayRelayError, ManagedAiGateway};
use crate::ai_models::{send_gateway_chat, ModelCenter, ModelError};

impl ManagedAiGateway {
    pub(super) fn chat_with_route_policy(
        &self,
        request: Value,
        limit: Option<Duration>,
        loopback_only: bool,
    ) -> Result<AiChatCompletionOutcome, AiGatewayRelayError> {
        let (client, base_url, default_model, timeout) = {
            let guard = self
                .inner
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(active) = guard.as_ref() else {
                return Err(AiGatewayRelayError::NotConfigured);
            };
            // Validate the same snapshot used for the request, not a prior status reply.
            if loopback_only && active.origin_kind != GatewayOriginKind::Loopback {
                return Err(ModelError::Unavailable(
                    "route target is blocked in strict local mode",
                )
                .into());
            }
            (
                active.client.clone(),
                active.base_url.clone(),
                active.default_model.clone(),
                active.timeout,
            )
        };
        let mut payload = request
            .as_object()
            .cloned()
            .ok_or_else(|| AiGatewayRelayError::InvalidRequest("JSON object required".into()))?;
        let model = payload
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or(default_model)
            .ok_or_else(|| {
                AiGatewayRelayError::InvalidRequest(
                    "model is required when no default Gateway model is configured".into(),
                )
            })?;
        payload.insert("model".to_owned(), json!(model));
        if !payload
            .get("messages")
            .and_then(Value::as_array)
            .is_some_and(|messages| !messages.is_empty())
        {
            return Err(AiGatewayRelayError::InvalidRequest(
                "messages must be a non-empty array".into(),
            ));
        }
        Ok(send_gateway_chat(
            &client,
            &base_url,
            self.models.as_ref().map(ModelCenter::protocol_cache),
            payload,
            &model,
            limit.map(|limit| timeout.min(limit)),
        )?)
    }
}
