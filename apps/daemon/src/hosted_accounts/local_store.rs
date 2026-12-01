//! Encrypted local hosted-account vault backed by `CredentialStore` plus short-lived AI confirmation state.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use loom_tool_registry::credentials::{
    CredentialInput, CredentialScope, CredentialStore, CredentialValueType,
};
use serde::{Deserialize, Serialize};

use super::types::{
    invalid, HostedAccountSource, HostedAccountSummary, HostedAiPolicy, HostedAuthMode,
    ValidatedUpsertInput, MAX_LOCAL_ACCOUNTS,
};
use crate::naccount::{error, Result};

const VAULT_CREDENTIAL_NAME: &str = "hosted-accounts-vault";
const APPROVAL_TTL_MS: u64 = 5 * 60 * 1000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LocalStoredAccount {
    pub id: String,
    pub platform: String,
    pub platform_name: String,
    pub label: String,
    pub account_hint: String,
    pub auth_mode: HostedAuthMode,
    pub ai_policy: HostedAiPolicy,
    pub endpoint_url: String,
    pub secrets: BTreeMap<String, String>,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalVaultDocument {
    #[serde(default)]
    accounts: Vec<LocalStoredAccount>,
}

#[derive(Default)]
struct AiConfirmationState {
    pending_requests: HashMap<String, u64>,
    approved_until_ms: HashMap<String, u64>,
}

fn store_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn confirmation_state() -> &'static Mutex<AiConfirmationState> {
    static STATE: OnceLock<Mutex<AiConfirmationState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(AiConfirmationState::default()))
}

pub(crate) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(crate) fn is_pending_ai_request(id: &str) -> bool {
    let Ok(state) = confirmation_state().lock() else {
        return false;
    };
    state.pending_requests.contains_key(id)
}

pub(crate) fn record_pending_ai_request(id: &str) {
    if let Ok(mut state) = confirmation_state().lock() {
        state.pending_requests.insert(id.to_owned(), now_millis());
    }
}

pub(crate) fn consume_or_check_ai_approval(id: &str) -> bool {
    let now = now_millis();
    let Ok(mut state) = confirmation_state().lock() else {
        return false;
    };
    state.approved_until_ms.retain(|_, exp| *exp > now);
    if state.approved_until_ms.remove(id).is_some() {
        state.pending_requests.remove(id);
        true
    } else {
        false
    }
}

pub(crate) fn set_ai_approval(id: &str, approved: bool) {
    let now = now_millis();
    if let Ok(mut state) = confirmation_state().lock() {
        state.pending_requests.remove(id);
        if approved {
            state
                .approved_until_ms
                .insert(id.to_owned(), now.saturating_add(APPROVAL_TTL_MS));
        } else {
            state.approved_until_ms.remove(id);
        }
    }
}

fn to_summary(entry: &LocalStoredAccount) -> HostedAccountSummary {
    HostedAccountSummary {
        id: entry.id.clone(),
        source: HostedAccountSource::Local,
        platform: entry.platform.clone(),
        platform_name: entry.platform_name.clone(),
        label: entry.label.clone(),
        account_hint: entry.account_hint.clone(),
        auth_mode: entry.auth_mode,
        ai_policy: entry.ai_policy,
        endpoint_url: entry.endpoint_url.clone(),
        created_at: entry.created_at,
        updated_at: entry.updated_at,
        pending_ai_request: is_pending_ai_request(&entry.id),
    }
}

fn credential_store(root: &Path) -> CredentialStore {
    CredentialStore::new(root.join("hosted-accounts"))
}

fn read_doc_unlocked(root: &Path) -> Result<LocalVaultDocument> {
    let store = credential_store(root);
    let Some(record) = store
        .reveal(VAULT_CREDENTIAL_NAME, &CredentialScope::default())
        .map_err(|_| error(500, "hosted_account_store_unavailable"))?
    else {
        return Ok(LocalVaultDocument::default());
    };
    serde_json::from_str(&record.value).map_err(|_| error(500, "hosted_account_store_invalid"))
}

fn write_doc_unlocked(root: &Path, doc: &LocalVaultDocument) -> Result<()> {
    let store = credential_store(root);
    if doc.accounts.is_empty() {
        let _ = store
            .delete(VAULT_CREDENTIAL_NAME, &CredentialScope::default())
            .map_err(|_| error(500, "hosted_account_store_unavailable"))?;
        return Ok(());
    }
    let serialized =
        serde_json::to_string(doc).map_err(|_| error(500, "hosted_account_store_invalid"))?;
    store
        .upsert(CredentialInput {
            name: VAULT_CREDENTIAL_NAME.to_owned(),
            value: serialized,
            value_type: CredentialValueType::Json,
            scope: CredentialScope::default(),
            expires_at: None,
        })
        .map_err(|_| error(500, "hosted_account_store_unavailable"))?;
    Ok(())
}

pub(crate) fn list_local(root: &Path) -> Result<Vec<HostedAccountSummary>> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| error(503, "hosted_account_busy"))?;
    let mut accounts = read_doc_unlocked(root)?
        .accounts
        .iter()
        .map(to_summary)
        .collect::<Vec<_>>();
    accounts.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(accounts)
}

pub(crate) fn read_all_local_full(root: &Path) -> Result<Vec<LocalStoredAccount>> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| error(503, "hosted_account_busy"))?;
    Ok(read_doc_unlocked(root)?.accounts)
}

pub(crate) fn get_local_full(
    root: &Path,
    id: &str,
) -> Result<Option<(HostedAccountSummary, BTreeMap<String, String>)>> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| error(503, "hosted_account_busy"))?;
    let doc = read_doc_unlocked(root)?;
    Ok(doc
        .accounts
        .into_iter()
        .find(|entry| entry.id == id)
        .map(|entry| {
            let summary = to_summary(&entry);
            (summary, entry.secrets)
        }))
}

pub(crate) fn upsert_local(
    root: &Path,
    input: ValidatedUpsertInput,
) -> Result<HostedAccountSummary> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| error(503, "hosted_account_busy"))?;
    let mut doc = read_doc_unlocked(root)?;
    let now = now_millis();
    if let Some(existing) = doc.accounts.iter_mut().find(|item| item.id == input.id) {
        existing.platform = input.platform;
        existing.platform_name = input.platform_name;
        existing.label = input.label;
        if !input.account_hint.is_empty() {
            existing.account_hint = input.account_hint;
        }
        existing.auth_mode = input.auth_mode;
        existing.ai_policy = input.ai_policy;
        existing.endpoint_url = input.endpoint_url;
        if let Some(secrets) = input.secrets {
            existing.secrets = secrets;
        }
        existing.updated_at = now;
        let summary = to_summary(existing);
        write_doc_unlocked(root, &doc)?;
        return Ok(summary);
    }

    if doc.accounts.len() >= MAX_LOCAL_ACCOUNTS {
        return Err(error(409, "hosted_account_limit_exceeded"));
    }
    let secrets = input.secrets.ok_or_else(invalid)?;
    let created = LocalStoredAccount {
        id: input.id,
        platform: input.platform,
        platform_name: input.platform_name,
        label: input.label,
        account_hint: input.account_hint,
        auth_mode: input.auth_mode,
        ai_policy: input.ai_policy,
        endpoint_url: input.endpoint_url,
        secrets,
        created_at: now,
        updated_at: now,
    };
    let summary = to_summary(&created);
    doc.accounts.push(created);
    write_doc_unlocked(root, &doc)?;
    Ok(summary)
}

pub(crate) fn delete_local_ids(root: &Path, ids: &[String]) -> Result<usize> {
    if ids.is_empty() {
        return Ok(0);
    }
    let _guard = store_lock()
        .lock()
        .map_err(|_| error(503, "hosted_account_busy"))?;
    let mut doc = read_doc_unlocked(root)?;
    let before = doc.accounts.len();
    doc.accounts.retain(|item| !ids.contains(&item.id));
    let removed = before.saturating_sub(doc.accounts.len());
    if removed > 0 {
        write_doc_unlocked(root, &doc)?;
    }
    for id in ids {
        set_ai_approval(id, false);
    }
    Ok(removed)
}
