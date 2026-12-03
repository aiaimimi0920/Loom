//! Validated domain types and secret-masking rules for hosted third-party accounts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::naccount::{error, Error, Result};

pub(crate) const MAX_LOCAL_ACCOUNTS: usize = 200;
pub(crate) const MAX_SECRET_FIELDS: usize = 16;
pub(crate) const MAX_SECRET_JSON_BYTES: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HostedAccountSource {
    Local,
    Cloud,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HostedAuthMode {
    Password,
    ApiKey,
    Cookie,
    Preset,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HostedAiPolicy {
    #[default]
    Allow,
    Confirm,
    Deny,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HostedAccountSummary {
    pub id: String,
    pub source: HostedAccountSource,
    pub platform: String,
    pub platform_name: String,
    pub label: String,
    pub account_hint: String,
    pub auth_mode: HostedAuthMode,
    pub ai_policy: HostedAiPolicy,
    pub endpoint_url: String,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(default)]
    pub pending_ai_request: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ValidatedUpsertInput {
    pub id: String,
    pub source: HostedAccountSource,
    pub platform: String,
    pub platform_name: String,
    pub label: String,
    pub account_hint: String,
    pub auth_mode: HostedAuthMode,
    pub ai_policy: HostedAiPolicy,
    pub endpoint_url: String,
    pub secrets: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawUpsertPayload {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    source: Option<HostedAccountSource>,
    platform: String,
    platform_name: String,
    label: String,
    #[serde(default)]
    account_hint: Option<String>,
    auth_mode: HostedAuthMode,
    #[serde(default)]
    ai_policy: HostedAiPolicy,
    #[serde(default)]
    endpoint_url: Option<String>,
    #[serde(default)]
    secrets: Option<BTreeMap<String, String>>,
}

pub(crate) fn invalid() -> Error {
    error(400, "hosted_account_invalid")
}

pub(crate) fn validate_entry_id(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 4
        || trimmed.len() > 64
        || !trimmed.as_bytes()[0].is_ascii_alphanumeric()
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(invalid());
    }
    Ok(trimmed.to_owned())
}

fn clean_text(raw: &str, max_chars: usize, allow_empty: bool) -> Result<String> {
    let trimmed = raw.trim();
    if (!allow_empty && trimmed.is_empty())
        || trimmed.chars().count() > max_chars
        || trimmed.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    Ok(trimmed.to_owned())
}

fn clean_endpoint_url(raw: Option<&str>) -> Result<String> {
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(String::new());
    };
    if value.len() > 512 || value.chars().any(char::is_control) {
        return Err(invalid());
    }
    let parsed = reqwest::Url::parse(value).map_err(|_| invalid())?;
    if !matches!(parsed.scheme(), "https" | "http")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(invalid());
    }
    Ok(parsed.into())
}

fn validate_secrets(
    raw: Option<BTreeMap<String, String>>,
) -> Result<Option<BTreeMap<String, String>>> {
    let Some(map) = raw else {
        return Ok(None);
    };
    if map.is_empty() || map.len() > MAX_SECRET_FIELDS {
        return Err(invalid());
    }
    let mut has_non_empty = false;
    for (key, value) in &map {
        if key.is_empty()
            || key.len() > 64
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            || value.chars().count() > 4096
            || value.contains('\0')
        {
            return Err(invalid());
        }
        if !value.trim().is_empty() {
            has_non_empty = true;
        }
    }
    if !has_non_empty {
        return Err(invalid());
    }
    let encoded = serde_json::to_vec(&map).map_err(|_| invalid())?;
    if encoded.len() > MAX_SECRET_JSON_BYTES {
        return Err(invalid());
    }
    Ok(Some(map))
}

fn mask_secret_preview(value: &str) -> String {
    let trimmed = value.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    if chars.len() <= 6 {
        return "••••••".to_owned();
    }
    let prefix: String = chars.iter().take(4).collect();
    let suffix: String = chars
        .iter()
        .rev()
        .take(3)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{prefix}••••{suffix}")
}

fn derive_account_hint(
    explicit: Option<&str>,
    secrets: Option<&BTreeMap<String, String>>,
) -> Result<String> {
    if let Some(hint) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return clean_text(hint, 160, false);
    }
    let Some(secrets) = secrets else {
        return Ok(String::new());
    };
    for clear_key in [
        "username",
        "email",
        "account",
        "appId",
        "corpId",
        "accessKeyId",
    ] {
        if let Some(value) = secrets
            .get(clear_key)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            return Ok(value.chars().take(120).collect());
        }
    }
    for secret_key in ["token", "apiKey", "appSecret", "secretAccessKey", "cookie"] {
        if let Some(value) = secrets
            .get(secret_key)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            return Ok(mask_secret_preview(value));
        }
    }
    Ok(String::new())
}

pub(crate) fn parse_upsert_payload(
    raw_body: &str,
    generated_id: &str,
) -> Result<ValidatedUpsertInput> {
    let parsed: RawUpsertPayload = serde_json::from_str(raw_body).map_err(|_| invalid())?;
    let id = match parsed
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(explicit) => validate_entry_id(explicit)?,
        None => validate_entry_id(generated_id)?,
    };
    let platform = clean_text(&parsed.platform, 64, false)?.to_ascii_lowercase();
    if !platform.as_bytes()[0].is_ascii_alphanumeric()
        || !platform
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(invalid());
    }
    let platform_name = clean_text(&parsed.platform_name, 80, false)?;
    let label = clean_text(&parsed.label, 120, false)?;
    let endpoint_url = clean_endpoint_url(parsed.endpoint_url.as_deref())?;
    let secrets = validate_secrets(parsed.secrets)?;
    let account_hint = derive_account_hint(parsed.account_hint.as_deref(), secrets.as_ref())?;
    Ok(ValidatedUpsertInput {
        id,
        source: parsed.source.unwrap_or(HostedAccountSource::Local),
        platform,
        platform_name,
        label,
        account_hint,
        auth_mode: parsed.auth_mode,
        ai_policy: parsed.ai_policy,
        endpoint_url,
        secrets,
    })
}
