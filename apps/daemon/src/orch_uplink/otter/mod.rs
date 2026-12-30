//! Child execution is opt-in on both ends. The registry, not the request body,
//! supplies the subject of the LAN lease. Only the uplink owns Hub credentials.
mod batch;
mod relay;
#[cfg(test)]
mod tests;
mod tunnel;
mod wire;

use super::{
    client,
    compute::{self, package},
    direct_connect, err, finish, parse_body,
    state::{self, PrincipalUplinkState as Owner},
    UplinkResult,
};
use crate::{
    hierarchy_devices, ManagedDeviceKind, ParsedHttpRequest, SharedDeviceRegistryStore as Registry,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};

pub(crate) const ROUTE: &str = "/v1/otter/orch-compute";
const PLATFORM: &str = "windows-x86_64";
const BUSY: &str = "orch_otter_busy";
const DENIED: &str = "orch_otter_device_denied";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Grant {
    epoch: u64,
    key: String,
    machine: Option<String>,
    grant_id: String,
    batch: String,
    manifest: Option<package::Manifest>,
    refresh: bool,
}

impl Grant {
    // Only a fingerprint crosses the Hub boundary. Package updates keep this grant.
    pub(super) fn compute_epoch(&self) -> String {
        crate::sha256_bytes(self.grant_id.as_bytes())
    }
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Action {
    Enable,
    Disable,
    Update,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Change {
    action: Action,
    device_ids: BTreeSet<String>,
}

fn online(s: &Owner) -> bool {
    s.can_execute && s.halted_reason.is_none() && direct_connect::is_worker_connected(&s.loom_id)
}

fn identity(store: &crate::DeviceRegistryStore, id: &str) -> UplinkResult<(u64, String)> {
    let d = store
        .authorized_keyed_device(id)
        .map_err(|_| err(403, DENIED))?;
    if d.is_local
        || !matches!(d.kind, ManagedDeviceKind::Computer)
        || d.address.trim().eq_ignore_ascii_case("otter://local")
    {
        return Err(err(403, DENIED));
    }
    Ok((
        d.session_epoch,
        d.public_key.clone().ok_or_else(|| err(403, DENIED))?,
    ))
}

fn computers(registry: &Registry) -> UplinkResult<Vec<crate::HierarchyDevice>> {
    let mut devices = hierarchy_devices(registry).map_err(|_| err(503, BUSY))?;
    devices.retain(|d| {
        !d.is_local
            && d.otter_connected.is_some()
            && matches!(d.kind, ManagedDeviceKind::Computer)
            && !d.address.trim().eq_ignore_ascii_case("otter://local")
    });
    Ok(devices)
}

pub(super) fn status(root: &Path, registry: &Registry) -> UplinkResult<Value> {
    let s = compute::current(root)?;
    let active = online(&s);
    let mut devices = Vec::new();
    let mut seen = BTreeSet::new();
    for d in computers(registry)? {
        seen.insert(d.id.clone());
        let grant = s.otter_compute.get(&d.id);
        let connected = d.enabled && d.otter_connected == Some(true);
        let mut row = json!({"hostId":d.id,"name":d.name,"online":connected,"enabled":grant.is_some(),
            "version":null,"code":null,"herdr":false,"status":"disabled"});
        if let Some(g) = grant {
            let valid = identity(&*registry.lock().map_err(|_| err(503, BUSY))?, &d.id)
                .is_ok_and(|(epoch, key)| epoch == g.epoch && key == g.key);
            if !valid {
                row["status"] = json!("failed");
                row["code"] = json!(DENIED);
            } else if !active || !connected {
                row["status"] = json!("offline");
            } else {
                relay::describe(root, &d.id, g, &mut row)?;
            }
        }
        devices.push(row);
    }
    // Device removal/rotation must not make an outstanding intent impossible to revoke.
    for id in s.otter_compute.keys().filter(|id| !seen.contains(*id)) {
        devices.push(
            json!({"hostId":id,"name":id,"online":false,"enabled":true,"status":"offline",
            "version":null,"code":null,"herdr":false}),
        );
    }
    Ok(json!({"packageConfigured":package::configured(),"devices":devices}))
}

pub(super) fn change(root: &Path, registry: &Registry, input: Change) -> UplinkResult<Value> {
    if input.device_ids.is_empty()
        || input.device_ids.len() > 127
        || input
            .device_ids
            .iter()
            .any(|id| id.trim().is_empty() || id.len() > 128)
    {
        return Err(err(400, "orch_uplink_input_invalid"));
    }
    let _guard = client::UPLINK_LOCK.lock().map_err(|_| err(503, BUSY))?;
    let mut s = compute::current(root)?;
    if input.action == Action::Disable {
        for id in &input.device_ids {
            if s.otter_compute.remove(id).is_some() {
                s.shared_device_ids.remove(id);
            }
        }
    } else {
        if !online(&s) {
            return Err(err(409, "orch_compute_inactive"));
        }
        if !package::configured() {
            return Err(err(503, "orch_package_unconfigured"));
        }
        let candidates = computers(registry)?;
        let store = registry.lock().map_err(|_| err(503, BUSY))?;
        let batch = uuid::Uuid::new_v4().simple().to_string();
        for id in &input.device_ids {
            if !candidates.iter().any(|d| d.enabled && &d.id == id) {
                return Err(err(403, DENIED));
            }
            let (epoch, key) = identity(&store, id)?;
            if let Some(g) = s.otter_compute.get_mut(id) {
                if g.epoch != epoch || g.key != key {
                    return Err(err(409, DENIED));
                }
                if input.action == Action::Update {
                    g.batch = batch.clone();
                    g.refresh = true;
                }
            } else if input.action == Action::Enable {
                s.otter_compute.insert(
                    id.clone(),
                    Grant {
                        epoch,
                        key,
                        machine: None,
                        grant_id: uuid::Uuid::new_v4().simple().to_string(),
                        batch: batch.clone(),
                        manifest: None,
                        refresh: true,
                    },
                );
            } else {
                return Err(err(409, "orch_compute_inactive"));
            }
            s.shared_device_ids.insert(id.clone());
        }
        if s.shared_device_ids.len() > 127 {
            return Err(err(400, "orch_uplink_input_invalid"));
        }
    }
    // Local revocation is durable even when publication loses its ACK.
    let saved = state::write_principal_state(root, s)?;
    if online(&saved) && input.action != Action::Update {
        client::publish_locked(
            root,
            registry,
            None,
            Some((&saved.loom_id, saved.enrollment_generation)),
        )?;
    }
    status(root, registry)
}

// The shared-device API, publish and explicit disable all cross this same
// durable boundary. A stale pending download cannot re-create a removed grant.
pub(super) fn reconcile_grants(root: &Path, before: &Owner, now: &Owner) {
    let removed: BTreeSet<_> = before
        .otter_compute
        .iter()
        .filter(|(id, old)| {
            !now.otter_compute
                .get(*id)
                .is_some_and(|g| g.grant_id == old.grant_id)
        })
        .map(|(id, _)| id.clone())
        .collect();
    if !removed.is_empty() {
        relay::retire(root, Some(&removed));
    }
    batch::retain(root, Some(now));
}

pub(super) fn stop(root: &Path) {
    relay::retire(root, None);
    batch::retain(root, None);
}

pub(crate) fn route_device(
    req: &ParsedHttpRequest,
    actor: Option<&str>,
    registry: &Registry,
    root: &Path,
) -> anyhow::Result<(u16, String)> {
    finish((|| {
        let id = actor
            .filter(|_| req.method == "POST")
            .ok_or_else(|| err(403, DENIED))?;
        let input: wire::Poll = parse_body(&req.body)?;
        input.check(id)?;
        relay::exchange(root, registry, req, id, input)
    })())
}
