//! Gateway origin normalization and Secondary Gateway (`Gateway 2`) persistence, CredentialStore key isolation, and chat execution.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use loom_gateway::{classify_gateway_origin, GatewayClient, GatewayClientConfig};
use loom_tool_registry::credentials::{
    CredentialInput, CredentialScope, CredentialStore, CredentialValueType,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::settings::validate_model_id;
use super::ModelError;
use crate::ai_gateway::{AiChatCompletionOutcome, AiGatewayRelayError};

const SECONDARY_SETTINGS_FILE: &str = "ai-gateway-secondary.json";
const SECONDARY_CREDENTIAL_KEY: &str = "bearer-token";
const SECONDARY_CREDENTIAL_SCOPE: &str = "neuro.official/ai-gateway-secondary";
const LOCAL_ENDPOINT_CREDENTIAL_SCOPE: &str = "neuro.official/ai-local-endpoint";

fn secondary_scope() -> CredentialScope {
    CredentialScope {
        framework_id: Some(SECONDARY_CREDENTIAL_SCOPE.to_owned()),
        art_id: None,
        mcp_server_id: None,
    }
}

fn legacy_local_scope() -> CredentialScope {
    CredentialScope {
        framework_id: Some(LOCAL_ENDPOINT_CREDENTIAL_SCOPE.to_owned()),
        art_id: None,
        mcp_server_id: None,
    }
}

/// Normalizes shorthand gateway origins (`4200`, `:4200`, `127.0.0.1:4200`, `localhost:4200`,
/// `192.168.1.10:4200`, `https://api.openai.com`) while still rejecting non-root paths such as `/v1`.
pub(crate) fn normalize_gateway_origin(raw: &str) -> Result<String, String> {
    let text = raw.trim();
    if text.is_empty() || text.len() > 512 {
        return Err("gateway base URL is required".into());
    }
    let port_only = text.strip_prefix(':').unwrap_or(text);
    let candidate = if !port_only.is_empty() && port_only.bytes().all(|b| b.is_ascii_digit()) {
        let port: u16 = port_only
            .parse()
            .map_err(|_| "gateway port is out of range".to_owned())?;
        if port == 0 {
            return Err("gateway port is out of range".into());
        }
        format!("http://127.0.0.1:{port}")
    } else if let Some(rest) = text.strip_prefix("http://localhost") {
        if rest.is_empty() || rest.starts_with(':') || rest == "/" {
            format!("http://127.0.0.1{}", rest.trim_end_matches('/'))
        } else {
            text.to_owned()
        }
    } else if let Some(rest) = text.strip_prefix("https://localhost") {
        if rest.is_empty() || rest.starts_with(':') || rest == "/" {
            format!("https://127.0.0.1{}", rest.trim_end_matches('/'))
        } else {
            text.to_owned()
        }
    } else if !text.contains("://") {
        if let Some(rest) = text.strip_prefix("localhost") {
            format!("http://127.0.0.1{}", rest.trim_end_matches('/'))
        } else {
            let host_part = text.split(':').next().unwrap_or(text);
            let is_local_or_lan = host_part.starts_with("127.")
                || host_part.starts_with("10.")
                || host_part.starts_with("192.168.")
                || host_part.starts_with("172.")
                || host_part.starts_with('[');
            if is_local_or_lan {
                format!("http://{}", text.trim_end_matches('/'))
            } else {
                format!("https://{}", text.trim_end_matches('/'))
            }
        }
    } else {
        text.trim_end_matches('/').to_owned()
    };

    classify_gateway_origin(&candidate).map_err(|err| err.to_string())?;
    Ok(candidate)
}

pub(crate) fn normalize_loopback_origin(raw: &str) -> Result<String, ModelError> {
    let mut cleaned = raw.trim().trim_end_matches('/');
    if let Some(stripped) = cleaned.strip_suffix("/v1") {
        cleaned = stripped.trim_end_matches('/');
    }
    let candidate = normalize_gateway_origin(cleaned)
        .map_err(|_| ModelError::Invalid("external origin must be an IP loopback origin"))?;
    GatewayClientConfig::new_loopback(&candidate)
        .map_err(|_| ModelError::Invalid("external origin must be an IP loopback origin"))?;
    Ok(candidate)
}

pub(super) fn load_legacy_local_token(root: &Path) -> Result<Option<String>, ModelError> {
    let store = CredentialStore::new(root);
    store
        .reveal(SECONDARY_CREDENTIAL_KEY, &legacy_local_scope())
        .map(|opt| opt.map(|d| d.value).filter(|v| !v.trim().is_empty()))
        .map_err(|err| ModelError::Persistence(anyhow::anyhow!(err.to_string())))
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PersistedSecondaryGateway {
    pub enabled: bool,
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    pub timeout_seconds: u64,
}

fn secondary_path(root: &Path) -> PathBuf {
    root.join("settings").join(SECONDARY_SETTINGS_FILE)
}

fn load_secondary_token(root: &Path) -> Result<Option<String>, ModelError> {
    let store = CredentialStore::new(root);
    store
        .reveal(SECONDARY_CREDENTIAL_KEY, &secondary_scope())
        .map(|opt| opt.map(|d| d.value).filter(|v| !v.trim().is_empty()))
        .map_err(|err| ModelError::Persistence(anyhow::anyhow!(err.to_string())))
}

fn update_secondary_token(
    root: &Path,
    auth_token: Option<&str>,
    clear: bool,
) -> Result<(), ModelError> {
    let store = CredentialStore::new(root);
    let scope = secondary_scope();
    if clear {
        store
            .delete(SECONDARY_CREDENTIAL_KEY, &scope)
            .map_err(|err| ModelError::Persistence(anyhow::anyhow!(err.to_string())))?;
    } else if let Some(token) = auth_token.map(str::trim).filter(|v| !v.is_empty()) {
        if token.len() > 4096 {
            return Err(ModelError::Invalid("gateway API token is too large"));
        }
        store
            .upsert(CredentialInput {
                name: SECONDARY_CREDENTIAL_KEY.to_owned(),
                value: token.to_owned(),
                value_type: CredentialValueType::String,
                scope,
                expires_at: None,
            })
            .map_err(|err| ModelError::Persistence(anyhow::anyhow!(err.to_string())))?;
    }
    Ok(())
}

fn commit_secondary(
    center: &super::ModelCenter,
    config: &PersistedSecondaryGateway,
    replacement: Option<&str>,
    clear: bool,
    previous: Option<&str>,
) -> Result<(), ModelError> {
    // Chat and management read under this same lock. Do not hold it across the probe.
    let _images = center.changing_secondary_image_origin(config.enabled, &config.base_url)?;
    let _snapshot = center.configuration.write()?;
    let token_changed = clear || replacement.is_some();
    if token_changed {
        update_secondary_token(&center.root, replacement, clear)?;
    }
    if let Err(save_error) = crate::write_json_atomically(&secondary_path(&center.root), config) {
        if token_changed {
            if let Err(error) = update_secondary_token(&center.root, previous, previous.is_none()) {
                return Err(ModelError::Persistence(save_error.context(format!(
                    "could not restore the previous secondary Gateway credential: {error}"
                ))));
            }
        }
        return Err(ModelError::Persistence(save_error));
    }
    Ok(())
}

fn requested_secondary_token(value: &Value) -> Result<Option<&str>, ModelError> {
    let token = value["authToken"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if token.is_some_and(|value| value.len() > 4096) {
        return Err(ModelError::Invalid("gateway API token is too large"));
    }
    Ok(token)
}

fn read_secondary(root: &Path) -> Result<Option<PersistedSecondaryGateway>, ModelError> {
    match fs::read(secondary_path(root)) {
        Ok(bytes) => {
            if bytes.len() > 524_288 {
                return Err(ModelError::Invalid("secondary gateway settings too large"));
            }
            let parsed: PersistedSecondaryGateway = serde_json::from_slice(&bytes)
                .map_err(|_| ModelError::Invalid("invalid secondary gateway settings"))?;
            Ok(Some(parsed))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

// Caller holds the model center configuration lock across the origin and secret reads.
pub(super) fn secondary_image_client(
    root: &Path,
) -> Result<Option<(String, GatewayClient)>, ModelError> {
    let Some(cfg) = read_secondary(root)?.filter(|c| c.enabled) else {
        return Ok(None);
    };
    let mut client = GatewayClientConfig::new(&cfg.base_url);
    if let Some(token) = load_secondary_token(root)? {
        client = client.with_auth_token(token);
    }
    let client =
        GatewayClient::new(client).map_err(|_| ModelError::Invalid("invalid secondary gateway"))?;
    Ok(Some((cfg.base_url, client)))
}

pub(super) fn secondary_status(root: &Path, include_credential: bool) -> Value {
    let has_token = include_credential && load_secondary_token(root).ok().flatten().is_some();
    match read_secondary(root).ok().flatten() {
        Some(cfg) if cfg.enabled && !cfg.base_url.trim().is_empty() => {
            let origin_kind = classify_gateway_origin(&cfg.base_url)
                .ok()
                .map(|k| k.as_str());
            json!({
                "mode": "gateway",
                "configured": true,
                "origin_kind": origin_kind,
                "base_url": cfg.base_url,
                "model": cfg.default_model,
                "timeout_seconds": cfg.timeout_seconds.clamp(1, 300),
                "has_token": has_token,
            })
        }
        _ => json!({
            "mode": "unconfigured",
            "configured": false,
            "has_token": has_token,
        }),
    }
}

pub(crate) fn extract_model_ids(payload: &Value) -> Vec<String> {
    let mut models = Vec::new();
    let candidates = payload
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| payload.get("models").and_then(Value::as_array))
        .or_else(|| payload.as_array());
    if let Some(items) = candidates {
        for item in items {
            let raw = item
                .as_str()
                .or_else(|| item.get("id").and_then(Value::as_str))
                .or_else(|| item.get("name").and_then(Value::as_str))
                .or_else(|| item.get("model").and_then(Value::as_str));
            if let Some(id) = raw.map(str::trim).filter(|s| !s.is_empty()) {
                if validate_model_id(id).is_ok() && !models.iter().any(|existing| existing == id) {
                    models.push(id.to_owned());
                    if models.len() >= 1024 {
                        break;
                    }
                }
            }
        }
    }
    models
}

pub(crate) fn probe_gateway_models(
    base_url: &str,
    token: Option<String>,
) -> Result<Value, AiGatewayRelayError> {
    let normalized =
        normalize_gateway_origin(base_url).map_err(AiGatewayRelayError::InvalidConfig)?;
    let mut cfg = GatewayClientConfig::new(normalized).with_timeout(Duration::from_secs(15));
    if let Some(secret) = token.filter(|t| !t.trim().is_empty()) {
        cfg = cfg.with_auth_token(secret);
    }
    let client = GatewayClient::new(cfg)?;
    Ok(client.list_models()?)
}

pub(super) fn update_secondary_config(
    center: &super::ModelCenter,
    value: Value,
) -> Result<Value, ModelError> {
    let _update = center.secondary_update.lock()?;
    let enabled = value
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let clear_token = value["clearAuthToken"].as_bool().unwrap_or(false);
    let timeout_seconds = value
        .get("timeoutSeconds")
        .and_then(Value::as_u64)
        .unwrap_or(60)
        .clamp(1, 300);

    if !enabled {
        let persisted = PersistedSecondaryGateway {
            enabled: false,
            base_url: String::new(),
            default_model: None,
            timeout_seconds,
        };
        let previous = if clear_token {
            load_secondary_token(&center.root)?
        } else {
            None
        };
        commit_secondary(center, &persisted, None, clear_token, previous.as_deref())?;
        return center.management();
    }

    let raw_url = value["baseUrl"]
        .as_str()
        .or_else(|| value["origin"].as_str())
        .ok_or(ModelError::Invalid("secondary gateway URL is required"))?;
    let base_url = normalize_gateway_origin(raw_url)
        .map_err(|_| ModelError::Invalid("invalid secondary gateway URL"))?;
    let explicit_model = value
        .get("defaultModel")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(ref model) = explicit_model {
        validate_model_id(model)?;
    }

    let auth_token = if clear_token {
        None
    } else {
        requested_secondary_token(&value)?
    };
    let previous = load_secondary_token(&center.root)?;
    let proposed = if clear_token {
        None
    } else {
        auth_token.or(previous.as_deref()).map(str::to_owned)
    };
    let discovered = if explicit_model.is_none() {
        probe_gateway_models(&base_url, proposed)
            .ok()
            .map(|res| extract_model_ids(&res))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let chosen_model = explicit_model.or_else(|| discovered.first().cloned());
    let persisted = PersistedSecondaryGateway {
        enabled: true,
        base_url,
        default_model: chosen_model.clone(),
        timeout_seconds,
    };
    commit_secondary(
        center,
        &persisted,
        auth_token,
        clear_token,
        previous.as_deref(),
    )?;

    if !discovered.is_empty() || chosen_model.is_some() {
        let mut current = center.configuration.write()?;
        let mut settings = current.settings.clone();
        for item in &discovered {
            if !settings.secondary_gateway_models.contains(item)
                && settings.secondary_gateway_models.len() < 1024
            {
                settings.secondary_gateway_models.push(item.clone());
            }
        }
        if let Some(ref m) = chosen_model {
            if !settings.secondary_gateway_models.contains(m)
                && settings.secondary_gateway_models.len() < 1024
            {
                settings.secondary_gateway_models.insert(0, m.clone());
            }
        }
        settings.validate()?;
        crate::write_json_atomically(
            &super::settings::Configuration::path(&center.root),
            &settings,
        )
        .map_err(ModelError::Persistence)?;
        current.settings = settings;
        current.persisted = true;
    }
    center.management()
}

pub(super) fn sync_secondary_models(
    center: &super::ModelCenter,
    value: Value,
) -> Result<Value, ModelError> {
    let _update = center.secondary_update.lock()?;
    let existing = read_secondary(&center.root)?;
    let raw_url = value
        .get("baseUrl")
        .or_else(|| value.get("origin"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| existing.as_ref().map(|c| c.base_url.clone()))
        .ok_or(ModelError::Invalid("secondary gateway URL is required"))?;
    let base_url = normalize_gateway_origin(&raw_url)
        .map_err(|_| ModelError::Invalid("invalid secondary gateway URL"))?;
    let provided_token = requested_secondary_token(&value)?;
    let previous = load_secondary_token(&center.root)?;
    let proposed = provided_token.or(previous.as_deref()).map(str::to_owned);
    let raw_models = probe_gateway_models(&base_url, proposed).map_err(|_| {
        ModelError::Unavailable("could not fetch /v1/models from secondary gateway")
    })?;
    let discovered = extract_model_ids(&raw_models);

    let default_model = existing
        .as_ref()
        .and_then(|c| c.default_model.clone())
        .filter(|m| !m.trim().is_empty())
        .or_else(|| discovered.first().cloned());
    let persisted = PersistedSecondaryGateway {
        enabled: true,
        base_url,
        default_model,
        timeout_seconds: existing.map_or(60, |c| c.timeout_seconds.clamp(1, 300)),
    };
    commit_secondary(
        center,
        &persisted,
        provided_token,
        false,
        previous.as_deref(),
    )?;

    {
        let mut current = center.configuration.write()?;
        let mut settings = current.settings.clone();
        for item in &discovered {
            if !settings.secondary_gateway_models.contains(item)
                && settings.secondary_gateway_models.len() < 1024
            {
                settings.secondary_gateway_models.push(item.clone());
            }
        }
        settings.validate()?;
        crate::write_json_atomically(
            &super::settings::Configuration::path(&center.root),
            &settings,
        )
        .map_err(ModelError::Persistence)?;
        current.settings = settings;
        current.persisted = true;
    }
    Ok(json!({
        "models": discovered,
        "inventory": center.management()?,
    }))
}

pub(crate) fn chat_secondary(
    center: &super::ModelCenter,
    request: Value,
    limit: Option<Duration>,
    loopback_only: bool,
) -> Result<AiChatCompletionOutcome, AiGatewayRelayError> {
    let (cfg, token) = {
        let _snapshot = center.configuration.read().map_err(ModelError::from)?;
        let Some(cfg) =
            read_secondary(&center.root)?.filter(|c| c.enabled && !c.base_url.trim().is_empty())
        else {
            return Err(AiGatewayRelayError::NotConfigured);
        };
        if loopback_only
            && classify_gateway_origin(&cfg.base_url)? != loom_gateway::GatewayOriginKind::Loopback
        {
            return Err(
                ModelError::Unavailable("route target is blocked in strict local mode").into(),
            );
        }
        (cfg, load_secondary_token(&center.root)?)
    };
    let mut payload = request
        .as_object()
        .cloned()
        .ok_or_else(|| AiGatewayRelayError::InvalidRequest("JSON object required".into()))?;
    let model = payload
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .or(cfg.default_model)
        .ok_or_else(|| {
            AiGatewayRelayError::InvalidRequest(
                "model is required when no default model is configured on Gateway 2".into(),
            )
        })?;
    payload.insert("model".into(), json!(model));

    let timeout = Duration::from_secs(cfg.timeout_seconds.clamp(1, 300));
    let mut client_cfg = GatewayClientConfig::new(cfg.base_url.clone()).with_timeout(timeout);
    if let Some(token) = token {
        client_cfg = client_cfg.with_auth_token(token);
    }
    let client = GatewayClient::new(client_cfg)?;
    let outcome = super::protocol_cache::send_gateway_chat(
        &client,
        &cfg.base_url,
        Some(center.protocol_cache()),
        payload,
        &model,
        limit.map(|l| timeout.min(l)),
    )?;
    if outcome.content.trim().is_empty() {
        return Err(ModelError::Unavailable("secondary gateway assistant content is empty").into());
    }
    Ok(outcome)
}
