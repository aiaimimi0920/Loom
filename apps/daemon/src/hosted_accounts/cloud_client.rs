//! NAccount cloud hosted-vault client adapter for Loom daemon.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};

use super::local_store::{is_pending_ai_request, LocalStoredAccount};
use super::types::{
    HostedAccountSource, HostedAccountSummary, HostedAiPolicy, HostedAuthMode, ValidatedUpsertInput,
};
use crate::naccount::{error, vault_call, Result};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudSummaryWire {
    id: String,
    platform: String,
    platform_name: String,
    label: String,
    #[serde(default)]
    account_hint: String,
    auth_mode: HostedAuthMode,
    ai_policy: HostedAiPolicy,
    #[serde(default)]
    endpoint_url: String,
    created_at: u64,
    updated_at: u64,
}

impl CloudSummaryWire {
    fn into_summary(self) -> HostedAccountSummary {
        let pending_ai_request = is_pending_ai_request(&self.id);
        HostedAccountSummary {
            id: self.id,
            source: HostedAccountSource::Cloud,
            platform: self.platform,
            platform_name: self.platform_name,
            label: self.label,
            account_hint: self.account_hint,
            auth_mode: self.auth_mode,
            ai_policy: self.ai_policy,
            endpoint_url: self.endpoint_url,
            created_at: self.created_at,
            updated_at: self.updated_at,
            pending_ai_request,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudListResponse {
    accounts: Vec<CloudSummaryWire>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudSingleResponse {
    account: CloudSummaryWire,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudRevealResponse {
    account: CloudSummaryWire,
    secrets: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudBatchResponse {
    synced_ids: Vec<String>,
}

pub(crate) fn list_cloud(root: &Path) -> Result<Vec<HostedAccountSummary>> {
    let raw = vault_call(root, "GET", "/api/vault/v1/accounts", None)?;
    let parsed: CloudListResponse =
        serde_json::from_value(raw).map_err(|_| error(502, "naccount_response_invalid"))?;
    Ok(parsed
        .accounts
        .into_iter()
        .map(CloudSummaryWire::into_summary)
        .collect())
}

pub(crate) fn upsert_cloud(
    root: &Path,
    input: ValidatedUpsertInput,
) -> Result<HostedAccountSummary> {
    let mut payload = json!({
        "platform": input.platform,
        "platformName": input.platform_name,
        "label": input.label,
        "accountHint": input.account_hint,
        "authMode": input.auth_mode,
        "aiPolicy": input.ai_policy,
        "endpointUrl": input.endpoint_url,
    });
    if let Some(secrets) = input.secrets {
        payload["secrets"] = serde_json::to_value(secrets).unwrap_or_else(|_| json!({}));
    }
    let path = format!("/api/vault/v1/accounts/{}", input.id);
    let raw = vault_call(root, "PUT", &path, Some(&payload))?;
    let parsed: CloudSingleResponse =
        serde_json::from_value(raw).map_err(|_| error(502, "naccount_response_invalid"))?;
    Ok(parsed.account.into_summary())
}

pub(crate) fn batch_sync_cloud(root: &Path, entries: &[LocalStoredAccount]) -> Result<Vec<String>> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let mut synced = Vec::new();
    for chunk in entries.chunks(50) {
        let items: Vec<Value> = chunk
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "platform": entry.platform,
                    "platformName": entry.platform_name,
                    "label": entry.label,
                    "accountHint": entry.account_hint,
                    "authMode": entry.auth_mode,
                    "aiPolicy": entry.ai_policy,
                    "endpointUrl": entry.endpoint_url,
                    "secrets": entry.secrets,
                })
            })
            .collect();
        let raw = vault_call(
            root,
            "POST",
            "/api/vault/v1/accounts/batch",
            Some(&json!({ "accounts": items })),
        )?;
        let parsed: CloudBatchResponse =
            serde_json::from_value(raw).map_err(|_| error(502, "naccount_response_invalid"))?;
        synced.extend(parsed.synced_ids);
    }
    Ok(synced)
}

pub(crate) fn reveal_cloud(
    root: &Path,
    id: &str,
) -> Result<(HostedAccountSummary, BTreeMap<String, String>)> {
    let path = format!("/api/vault/v1/accounts/{id}/reveal");
    let raw = vault_call(root, "POST", &path, Some(&json!({})))?;
    let parsed: CloudRevealResponse =
        serde_json::from_value(raw).map_err(|_| error(502, "naccount_response_invalid"))?;
    Ok((parsed.account.into_summary(), parsed.secrets))
}

pub(crate) fn delete_cloud(root: &Path, id: &str) -> Result<()> {
    let path = format!("/api/vault/v1/accounts/{id}");
    let _ = vault_call(root, "DELETE", &path, None)?;
    Ok(())
}
