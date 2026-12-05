// HTTP routes for the global AI Gateway relay (/v1/ai/*).
fn route_ai_gateway(
    request: &ParsedHttpRequest,
    route_path: &str,
    admin_authenticated: bool,
    ai_gateway: &SharedAiGateway,
    control_plane_root: &Path,
) -> Option<Result<(u16, String)>> {
    if !route_path.starts_with("/v1/ai/") {
        return None;
    }
    if route_path.starts_with("/v1/ai/routing")
        || route_path == "/v1/ai/capability-model"
        || route_path == "/v1/ai/gateway-models"
        || route_path == "/v1/ai/secondary-config"
        || route_path == "/v1/ai/secondary-models"
        || route_path.starts_with("/v1/ai/local-models/")
        || route_path.starts_with("/v1/ai/runtime/")
        || route_path == "/v1/ai/test"
    {
        return Some(if !admin_authenticated {
            structured_error(
                403,
                json!({"code": "ai_gateway_admin_required", "message": "AI model management requires Loom administrator credentials"}),
            )
        } else {
            route_model_management(request, route_path, ai_gateway)
        });
    }
    Some(match (request.method.as_str(), route_path) {
        ("GET", "/v1/ai/status") => ai_status(ai_gateway),
        ("GET", "/v1/ai/config") => {
            if !admin_authenticated {
                return Some(structured_error(
                    403,
                    json!({
                        "code": "ai_gateway_admin_required",
                        "message": "AI Gateway configuration requires Loom administrator credentials",
                    }),
                ));
            }
            ai_status(ai_gateway)
        }
        ("PUT", "/v1/ai/config") => {
            if !admin_authenticated {
                return Some(structured_error(
                    403,
                    json!({
                        "code": "ai_gateway_admin_required",
                        "message": "AI Gateway configuration requires Loom administrator credentials",
                    }),
                ));
            }
            let update: AiGatewayConfigUpdate = match serde_json::from_str(&request.body) {
                Ok(update) => update,
                Err(error) => {
                    return Some(structured_error(
                        400,
                        json!({
                            "code": "invalid_request",
                            "message": format!("invalid AI Gateway configuration payload: {error}"),
                        }),
                    ))
                }
            };
            match ai_gateway.update_config(update, control_plane_root) {
                Ok(status) => serde_json::to_string(&status)
                    .map(|body| (200, body))
                    .map_err(Into::into),
                Err(error) => ai_gateway_error_response(error),
            }
        }
        ("GET", "/v1/ai/models") => match ai_gateway.model_center().map_or_else(
            || ai_gateway.list_models(),
            |center| center.models(ai_gateway.as_ref()),
        ) {
            Ok(models) => serde_json::to_string(&models)
                .map(|body| (200, body))
                .map_err(Into::into),
            Err(error) => ai_gateway_error_response(error),
        },
        ("POST", "/v1/ai/chat/completions") => {
            let payload: Value = match serde_json::from_str(&request.body) {
                Ok(payload) => payload,
                Err(_) => return Some(bad_request("invalid AI chat completion request JSON")),
            };
            match ai_models::chat(ai_gateway.as_ref(), payload, None) {
                Ok((outcome, _)) => serde_json::to_string(&outcome.response)
                    .map(|body| (200, body))
                    .map_err(Into::into),
                Err(error) => ai_gateway_error_response(error),
            }
        }
        _ => structured_error(
            404,
            json!({
                "code": "ai_gateway_route_not_found",
                "message": "unknown /v1/ai endpoint",
            }),
        ),
    })
}

fn ai_status(gateway: &SharedAiGateway) -> Result<(u16, String)> {
    let mut status = serde_json::to_value(gateway.status())?;
    if let Some(center) = gateway.model_center() {
        match center.summary() {
            Ok(routing) => status["routing"] = routing,
            Err(error) => return ai_gateway_error_response(error.into()),
        }
    }
    Ok((200, serde_json::to_string(&status)?))
}

fn route_model_management(
    request: &ParsedHttpRequest,
    path: &str,
    gateway: &SharedAiGateway,
) -> Result<(u16, String)> {
    let Some(center) = gateway.model_center() else {
        return ai_gateway_error_response(
            ai_models::ModelError::Unavailable("AI model management is unavailable").into(),
        );
    };
    let body = || {
        serde_json::from_str::<Value>(&request.body)
            .map_err(|_| ai_models::ModelError::Invalid("invalid AI model request JSON"))
    };
    let result = match (request.method.as_str(), path) {
        ("GET", "/v1/ai/routing") => center.management(),
        ("PUT", "/v1/ai/routing") => body().and_then(|value| center.update(value)),
        ("PUT", "/v1/ai/capability-model") => body().and_then(|value| {
            let qualified_id = value["qualifiedId"]
                .as_str()
                .ok_or(ai_models::ModelError::Invalid("qualifiedId is required"))?;
            let binding = match value.get("binding") {
                None | Some(Value::Null) => None,
                Some(raw) => Some(
                    serde_json::from_value::<ai_models::settings::CapabilityModelBinding>(
                        raw.clone(),
                    )
                    .map_err(|_| {
                        ai_models::ModelError::Invalid("invalid capability model binding")
                    })?,
                ),
            };
            center.set_capability_model(qualified_id, binding)
        }),
        ("GET", "/v1/ai/gateway-models") => {
            return match gateway.list_models() {
                Ok(models) => Ok((200, serde_json::to_string(&models)?)),
                Err(error) => ai_gateway_error_response(error),
            };
        }
        ("POST", "/v1/ai/gateway-models") => {
            let parsed = if request.body.trim().is_empty() {
                json!({})
            } else {
                match body() {
                    Ok(v) => v,
                    Err(e) => return ai_gateway_error_response(e.into()),
                }
            };
            let base_url = parsed
                .get("baseUrl")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let token = parsed
                .get("authToken")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let models_res = match base_url {
                Some(url) if token.is_some() || gateway.status().base_url.as_deref() != Some(url) => {
                    ai_models::external::probe_gateway_models(url, token)
                }
                _ => gateway.list_models(),
            };
            return match models_res {
                Ok(models) => Ok((200, serde_json::to_string(&models)?)),
                Err(error) => ai_gateway_error_response(error),
            };
        }
        ("PUT", "/v1/ai/secondary-config") => {
            body().and_then(|value| center.update_secondary_gateway(value))
        }
        ("POST", "/v1/ai/secondary-models") => {
            let parsed = if request.body.trim().is_empty() {
                Ok(json!({}))
            } else {
                body()
            };
            parsed.and_then(|value| center.sync_secondary_models(value))
        }
        ("POST", "/v1/ai/runtime/stop") => center.stop().and_then(|()| center.summary()),
        ("POST", "/v1/ai/local-models/download") => {
            body().and_then(|value| center.start_download(value))
        }
        ("POST", "/v1/ai/local-models/pause") => body().and_then(|value| {
            let id = value["id"]
                .as_str()
                .ok_or(ai_models::ModelError::Invalid("download id is required"))?;
            let paused = value["paused"].as_bool().unwrap_or(true);
            center.pause_download(id, paused)
        }),
        ("POST", "/v1/ai/local-models/cancel") => body().and_then(|value| {
            let id = value["id"]
                .as_str()
                .ok_or(ai_models::ModelError::Invalid("download id is required"))?;
            center.cancel_download(id, value["discard"].as_bool().unwrap_or(false))
        }),
        ("POST", "/v1/ai/local-models/delete") => body().and_then(|value| {
            let name = value["name"]
                .as_str()
                .ok_or(ai_models::ModelError::Invalid("model name is required"))?;
            center.delete(name).and_then(|()| center.management())
        }),
        ("POST", "/v1/ai/test") => {
            let Ok(body) = body() else {
                return bad_request("invalid model test JSON");
            };
            let mode = body["mode"].as_str();
            let channel = body["channel"].as_str();
            if channel.is_none() && !matches!(mode, Some("local" | "gateway" | "auto")) {
                return bad_request("AI model test requires channel or mode");
            }
            if let Some(ch) = channel {
                if !matches!(ch, "gateway1" | "gateway2" | "local_gguf") {
                    return bad_request("AI model test channel must be gateway1, gateway2, or local_gguf");
                }
            }
            let test_payload = json!({
                "messages": [{"role":"user","content":"Reply with the single word OK."}]
            });
            let explicit_model = body["model"]
                .as_str()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            return match ai_models::test_endpoint_chat(
                gateway.as_ref(),
                test_payload,
                mode,
                channel,
                explicit_model,
            ) {
                Ok((outcome, source)) if !outcome.content.trim().is_empty() => Ok((
                    200,
                    json!({"ok": true, "source": source, "model": outcome.model}).to_string(),
                )),
                Ok(_) => structured_error(
                    502,
                    json!({"code": "invalid_ai_response", "message": "AI assistant content is empty"}),
                ),
                Err(error) => ai_gateway_error_response(error),
            };
        }
        _ => {
            return structured_error(
                404,
                json!({"code": "ai_gateway_route_not_found", "message": "unknown /v1/ai endpoint"}),
            )
        }
    };
    match result {
        Ok(value) => Ok((200, serde_json::to_string(&value)?)),
        Err(error) => ai_gateway_error_response(error.into()),
    }
}

fn ai_gateway_error_response(error: AiGatewayRelayError) -> Result<(u16, String)> {
    match error {
        AiGatewayRelayError::NotConfigured => structured_error(
            503,
            json!({
                "code": "ai_gateway_not_configured",
                "message": error.to_string(),
                "retryable": false,
            }),
        ),
        AiGatewayRelayError::InvalidRequest(message) => structured_error(
            400,
            json!({
                "code": "invalid_ai_request",
                "message": message,
            }),
        ),
        AiGatewayRelayError::InvalidConfig(message) => structured_error(
            400,
            json!({
                "code": "invalid_ai_gateway_config",
                "message": message,
            }),
        ),
        AiGatewayRelayError::Storage(message) => structured_error(
            500,
            json!({
                "code": "ai_gateway_storage_failed",
                "message": truncate_diagnostic(message, 256),
            }),
        ),
        AiGatewayRelayError::Upstream(upstream) => structured_error(
            502,
            json!({
                "code": "ai_gateway_upstream_failed",
                "message": truncate_diagnostic(upstream.to_string(), 256),
                "retryable": true,
            }),
        ),
        AiGatewayRelayError::Local(error) => {
            let (status, code) = match error {
                ai_models::ModelError::Invalid(_) => (400, "invalid_ai_model_request"),
                ai_models::ModelError::Unavailable(_) => (503, "ai_model_unavailable"),
                _ => (500, "ai_model_storage_failed"),
            };
            structured_error(status, json!({"code": code, "message": error.to_string()}))
        }
    }
}
