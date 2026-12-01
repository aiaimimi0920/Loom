//! Unified local + NAccount cloud third-party account hosting and MCP credential broker.

mod cloud_client;
mod local_store;
pub(crate) mod types;

use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::naccount::{error, is_signed_in, Result};
use cloud_client::{batch_sync_cloud, delete_cloud, list_cloud, reveal_cloud, upsert_cloud};
use local_store::{
    consume_or_check_ai_approval, delete_local_ids, get_local_full, list_local,
    read_all_local_full, record_pending_ai_request, set_ai_approval, upsert_local,
};
use types::{
    invalid, parse_upsert_payload, validate_entry_id, HostedAccountSource, HostedAccountSummary,
    HostedAiPolicy,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TargetEntryRequest {
    id: String,
    source: HostedAccountSource,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SyncRequest {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    all: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApprovalRequest {
    id: String,
    approved: bool,
}

fn combined_list(root: &Path) -> Result<(Vec<HostedAccountSummary>, bool, Option<String>)> {
    let mut accounts = list_local(root)?;
    let signed_in = is_signed_in(root);
    let mut cloud_warning = None;
    if signed_in {
        match list_cloud(root) {
            Ok(mut cloud_items) => {
                accounts.append(&mut cloud_items);
            }
            Err(err) if err.status == 401 => {
                return Ok((accounts, false, None));
            }
            Err(err) => {
                cloud_warning = Some(err.code.to_owned());
            }
        }
    }
    accounts.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok((accounts, signed_in, cloud_warning))
}

pub(crate) fn handle(root: &Path, action: &str, raw_body: &str) -> Result<Value> {
    match action {
        "list" => {
            let (accounts, cloud_signed_in, cloud_warning) = combined_list(root)?;
            Ok(json!({
                "accounts": accounts,
                "cloudSignedIn": cloud_signed_in,
                "cloudWarning": cloud_warning,
            }))
        }
        "upsert" => {
            let generated = format!("acc_{}", Uuid::new_v4().simple());
            let input = parse_upsert_payload(raw_body, &generated)?;
            let summary = match input.source {
                HostedAccountSource::Local => upsert_local(root, input)?,
                HostedAccountSource::Cloud => {
                    if !is_signed_in(root) {
                        return Err(error(401, "naccount_login_required"));
                    }
                    upsert_cloud(root, input)?
                }
            };
            Ok(json!({ "account": summary }))
        }
        "reveal" => {
            let req: TargetEntryRequest = serde_json::from_str(raw_body).map_err(|_| invalid())?;
            let id = validate_entry_id(&req.id)?;
            let (account, secrets) = match req.source {
                HostedAccountSource::Local => get_local_full(root, &id)?
                    .ok_or_else(|| error(404, "hosted_account_not_found"))?,
                HostedAccountSource::Cloud => reveal_cloud(root, &id)?,
            };
            Ok(json!({ "account": account, "secrets": secrets }))
        }
        "delete" => {
            let req: TargetEntryRequest = serde_json::from_str(raw_body).map_err(|_| invalid())?;
            let id = validate_entry_id(&req.id)?;
            match req.source {
                HostedAccountSource::Local => {
                    let removed = delete_local_ids(root, std::slice::from_ref(&id))?;
                    if removed == 0 {
                        return Err(error(404, "hosted_account_not_found"));
                    }
                }
                HostedAccountSource::Cloud => {
                    delete_cloud(root, &id)?;
                    set_ai_approval(&id, false);
                }
            }
            Ok(json!({ "deleted": true, "id": id }))
        }
        "sync" => {
            if !is_signed_in(root) {
                return Err(error(401, "naccount_login_required"));
            }
            let req: SyncRequest = serde_json::from_str(raw_body).map_err(|_| invalid())?;
            let all_local = read_all_local_full(root)?;
            let targets = if req.all {
                all_local
            } else if let Some(raw_id) = req.id.as_deref() {
                let id = validate_entry_id(raw_id)?;
                let found = all_local
                    .into_iter()
                    .find(|item| item.id == id)
                    .ok_or_else(|| error(404, "hosted_account_not_found"))?;
                vec![found]
            } else {
                return Err(invalid());
            };
            let synced_ids = batch_sync_cloud(root, &targets)?;
            delete_local_ids(root, &synced_ids)?;
            let (accounts, cloud_signed_in, cloud_warning) = combined_list(root)?;
            Ok(json!({
                "syncedIds": synced_ids,
                "accounts": accounts,
                "cloudSignedIn": cloud_signed_in,
                "cloudWarning": cloud_warning,
            }))
        }
        "approve" => {
            let req: ApprovalRequest = serde_json::from_str(raw_body).map_err(|_| invalid())?;
            let id = validate_entry_id(&req.id)?;
            set_ai_approval(&id, req.approved);
            Ok(json!({ "id": id, "approved": req.approved }))
        }
        _ => Err(error(404, "hosted_account_route_unknown")),
    }
}

pub(crate) fn mcp_list_accounts(
    root: &Path,
    platform_filter: Option<&str>,
    query_filter: Option<&str>,
) -> std::result::Result<Value, (i32, String)> {
    let (accounts, cloud_signed_in, _) = combined_list(root).map_err(|e| {
        (
            -32000,
            format!("failed to list hosted accounts: {}", e.code),
        )
    })?;
    let platform_norm = platform_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let query_norm = query_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let visible = accounts
        .into_iter()
        .filter(|acc| acc.ai_policy != HostedAiPolicy::Deny)
        .filter(|acc| {
            platform_norm
                .as_ref()
                .is_none_or(|p| acc.platform == *p || acc.platform_name.to_ascii_lowercase() == *p)
        })
        .filter(|acc| {
            query_norm.as_ref().is_none_or(|q| {
                acc.platform.contains(q)
                    || acc.platform_name.to_ascii_lowercase().contains(q)
                    || acc.label.to_ascii_lowercase().contains(q)
                    || acc.account_hint.to_ascii_lowercase().contains(q)
            })
        })
        .map(|acc| {
            json!({
                "id": acc.id,
                "source": acc.source,
                "platform": acc.platform,
                "platformName": acc.platform_name,
                "label": acc.label,
                "accountHint": acc.account_hint,
                "authMode": acc.auth_mode,
                "aiPolicy": acc.ai_policy,
                "endpointUrl": acc.endpoint_url,
            })
        })
        .collect::<Vec<_>>();

    Ok(json!({
        "cloudSignedIn": cloud_signed_in,
        "accounts": visible,
    }))
}

pub(crate) fn mcp_resolve_credentials(
    root: &Path,
    id: Option<&str>,
    platform: Option<&str>,
) -> std::result::Result<Value, (i32, String)> {
    let (accounts, _, _) = combined_list(root).map_err(|e| {
        (
            -32000,
            format!("failed to read hosted accounts: {}", e.code),
        )
    })?;

    let target = if let Some(raw_id) = id.map(str::trim).filter(|s| !s.is_empty()) {
        accounts
            .into_iter()
            .find(|item| item.id == raw_id)
            .ok_or_else(|| (-32004, format!("hosted account `{raw_id}` not found")))?
    } else if let Some(raw_platform) = platform
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    {
        let mut matches = accounts
            .into_iter()
            .filter(|item| {
                item.ai_policy != HostedAiPolicy::Deny
                    && (item.platform == raw_platform
                        || item.platform_name.to_ascii_lowercase() == raw_platform)
            })
            .collect::<Vec<_>>();
        if matches.is_empty() {
            return Err((
                -32004,
                format!("no authorized hosted account found for platform `{raw_platform}`"),
            ));
        }
        if matches.len() > 1 {
            return Err((
                -32602,
                format!("multiple hosted accounts match `{raw_platform}`; call `loom_hosted_accounts_list` and specify `id`"),
            ));
        }
        matches.remove(0)
    } else {
        return Err((-32602, "either `id` or `platform` is required".to_owned()));
    };

    match target.ai_policy {
        HostedAiPolicy::Deny => {
            return Err((
                -32003,
                format!(
                    "hosted account `{}` ({}) is paused by user policy",
                    target.label, target.platform_name
                ),
            ));
        }
        HostedAiPolicy::Confirm => {
            if !consume_or_check_ai_approval(&target.id) {
                record_pending_ai_request(&target.id);
                return Err((
                    -32003,
                    format!(
                        "hosted account `{}` ({}) requires user confirmation; ask the user to click 'Approve AI Access' in Loom Account workspace and retry",
                        target.label, target.platform_name
                    ),
                ));
            }
        }
        HostedAiPolicy::Allow => {}
    }

    let (resolved, secrets) = match target.source {
        HostedAccountSource::Local => get_local_full(root, &target.id)
            .map_err(|e| (-32000, e.code.to_owned()))?
            .ok_or_else(|| (-32004, format!("hosted account `{}` not found", target.id)))?,
        HostedAccountSource::Cloud => {
            reveal_cloud(root, &target.id).map_err(|e| (-32000, e.code.to_owned()))?
        }
    };

    Ok(json!({
        "id": resolved.id,
        "source": resolved.source,
        "platform": resolved.platform,
        "platformName": resolved.platform_name,
        "label": resolved.label,
        "accountHint": resolved.account_hint,
        "authMode": resolved.auth_mode,
        "endpointUrl": resolved.endpoint_url,
        "secrets": secrets,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_hosted_accounts_encrypt_persist_and_enforce_ai_policies() {
        let root =
            std::env::temp_dir().join(format!("loom-hosted-test-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).unwrap();

        let created = handle(
            &root,
            "upsert",
            r#"{"source":"local","platform":"github","platformName":"GitHub","label":"研发主号","authMode":"api_key","aiPolicy":"allow","endpointUrl":"https://github.com","secrets":{"token":"ghp_1234567890abcdef"}}"#,
        )
        .unwrap();
        let id = created["account"]["id"].as_str().unwrap().to_owned();
        assert_eq!(created["account"]["accountHint"], "ghp_••••def");

        let listed = mcp_list_accounts(&root, Some("github"), None).unwrap();
        assert_eq!(listed["accounts"].as_array().unwrap().len(), 1);
        assert!(!listed.to_string().contains("ghp_1234567890abcdef"));

        let resolved = mcp_resolve_credentials(&root, Some(&id), None).unwrap();
        assert_eq!(resolved["secrets"]["token"], "ghp_1234567890abcdef");

        // Switch policy to confirm -> blocks until approved once.
        handle(
            &root,
            "upsert",
            &format!(
                r#"{{"id":"{id}","source":"local","platform":"github","platformName":"GitHub","label":"研发主号","authMode":"api_key","aiPolicy":"confirm","endpointUrl":"https://github.com"}}"#
            ),
        )
        .unwrap();
        assert!(mcp_resolve_credentials(&root, Some(&id), None).is_err());
        let pending_list = handle(&root, "list", "{}").unwrap();
        assert_eq!(pending_list["accounts"][0]["pendingAiRequest"], true);

        handle(
            &root,
            "approve",
            &format!(r#"{{"id":"{id}","approved":true}}"#),
        )
        .unwrap();
        assert!(mcp_resolve_credentials(&root, Some(&id), None).is_ok());
        // Approval is one-time consumption!
        assert!(mcp_resolve_credentials(&root, Some(&id), None).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
