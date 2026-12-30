use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::identity::principal_slot_id;
use super::{err, UplinkResult};

const STATE_FILE_REL: &str = "settings/orch-uplink.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PendingPublication {
    pub catalog_revision: u64,
    pub published_at_ms: u64,
    pub submission_digest: String,
    pub raw_body: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrincipalUplinkState {
    pub issuer: String,
    pub principal: String,
    pub audience: String,
    pub loom_id: String,
    pub public_key: String,
    pub label: String,
    pub workspace: Option<String>,
    pub binding_version: u64,
    pub enrollment_generation: u64,
    pub enrolled_at_ms: u64,
    #[serde(default)]
    pub last_proof_at_ms: u64,
    #[serde(default)]
    pub shared_device_ids: BTreeSet<String>,
    #[serde(default)]
    pub last_confirmed_revision: u64,
    #[serde(default)]
    pub pending_publication: Option<PendingPublication>,
    #[serde(default)]
    pub halted_reason: Option<String>,
    #[serde(default)]
    pub ws_url: Option<String>,
    #[serde(default)]
    pub node_token: Option<String>,
    #[serde(default)]
    pub can_execute: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) local_compute: Option<super::compute::Grant>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) otter_compute: BTreeMap<String, super::otter::Grant>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UplinkStateDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub principals: BTreeMap<String, PrincipalUplinkState>,
}

const fn default_schema_version() -> u32 {
    1
}

fn state_path(root: &Path) -> PathBuf {
    root.join(STATE_FILE_REL)
}

pub(crate) fn load_document(root: &Path) -> UplinkResult<UplinkStateDocument> {
    let path = state_path(root);
    match fs::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|_| err(500, "orch_uplink_state_corrupt"))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(UplinkStateDocument {
            schema_version: 1,
            principals: BTreeMap::new(),
        }),
        Err(_) => Err(err(500, "orch_uplink_state_unavailable")),
    }
}

pub(crate) fn save_document(root: &Path, doc: &UplinkStateDocument) -> UplinkResult<()> {
    let path = state_path(root);
    crate::write_json_atomically(&path, doc)
        .map_err(|_| err(500, "orch_uplink_state_persist_failed"))
}

pub(crate) fn read_principal_state(
    root: &Path,
    issuer: &str,
    principal: &str,
) -> UplinkResult<Option<PrincipalUplinkState>> {
    let doc = load_document(root)?;
    let slot = principal_slot_id(issuer, principal);
    Ok(doc
        .principals
        .get(&slot)
        .filter(|s| s.issuer == issuer && s.principal == principal)
        .cloned())
}

pub(crate) fn write_principal_state(
    root: &Path,
    mut state: PrincipalUplinkState,
) -> UplinkResult<PrincipalUplinkState> {
    state
        .otter_compute
        .retain(|id, _| state.shared_device_ids.contains(id));
    let mut doc = load_document(root)?;
    let slot = principal_slot_id(&state.issuer, &state.principal);
    let prior = doc.principals.insert(slot, state.clone());
    save_document(root, &doc)?;
    if let Some(before) = prior.filter(|s| !s.otter_compute.is_empty()) {
        super::otter::reconcile_grants(root, &before, &state);
    }
    Ok(state)
}

pub(crate) fn remove_principal_state(
    root: &Path,
    issuer: &str,
    principal: &str,
) -> UplinkResult<()> {
    let mut doc = load_document(root)?;
    let slot = principal_slot_id(issuer, principal);
    if doc.principals.remove(&slot).is_some() {
        save_document(root, &doc)?;
    }
    Ok(())
}

pub(crate) fn status_json(state: Option<&PrincipalUplinkState>, signed_in: bool) -> Value {
    if !signed_in {
        return json!({
            "status": "signed_out",
            "signedIn": false,
            "canExecute": false,
        });
    }
    let Some(s) = state else {
        return json!({
            "status": "unregistered",
            "signedIn": true,
            "canExecute": false,
        });
    };
    let ws_connected = super::direct_connect::is_worker_connected(&s.loom_id);
    let status = if s.halted_reason.is_some() {
        "halted"
    } else if s.can_execute && ws_connected {
        "connected"
    } else if s.workspace.is_some() && s.enrollment_generation > 0 {
        "enrolled"
    } else {
        "unregistered"
    };
    json!({
        "status": status,
        "signedIn": true,
        "loomId": s.loom_id,
        "label": s.label,
        "audience": s.audience,
        "workspace": s.workspace,
        "wsUrl": s.ws_url,
        "wsConnected": ws_connected,
        "bindingVersion": s.binding_version,
        "enrollmentGeneration": s.enrollment_generation,
        "enrolledAtMs": s.enrolled_at_ms,
        "lastConfirmedRevision": s.last_confirmed_revision,
        "pendingRevision": s.pending_publication.as_ref().map(|p| p.catalog_revision),
        "haltedReason": s.halted_reason,
        "sharedDeviceIds": s.shared_device_ids,
        "canExecute": s.can_execute && ws_connected && s.halted_reason.is_none(),
    })
}
