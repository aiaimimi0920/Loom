use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

use crate::{hierarchy_devices, otter_sync, ManagedDeviceKind, SharedDeviceRegistryStore};

use super::{err, state::PrincipalUplinkState, UplinkResult};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogApp {
    pub app_id: String,
    pub display_name: String,
    pub connected: bool,
    pub execution_state: Option<String>,
    pub can_execute: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogConnection {
    pub kind: String,
    pub state: String,
    pub online: Option<bool>,
    pub can_execute: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogHost {
    pub host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compute_epoch: Option<String>,
    pub identity_scope: String,
    pub name: String,
    pub kind: String,
    pub is_local: bool,
    pub enabled: bool,
    pub online: Option<bool>,
    pub last_seen_at: Option<u64>,
    pub apps: Vec<CatalogApp>,
    pub connections: Vec<CatalogConnection>,
    pub can_execute: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogPayload {
    pub protocol: String,
    pub loom_id: String,
    pub catalog_revision: u64,
    pub published_at_ms: u64,
    pub hosts: Vec<CatalogHost>,
}

fn sanitize_text(raw: &str, max_chars: usize, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn kind_slug(kind: ManagedDeviceKind) -> &'static str {
    match kind {
        ManagedDeviceKind::Computer => "computer",
        ManagedDeviceKind::Tablet => "tablet",
        ManagedDeviceKind::Phone => "phone",
        ManagedDeviceKind::Other => "other",
    }
}

// The signed publication must use the very same owner snapshot for sharing,
// compute consent and signing. Plain device listings need no grant metadata.
pub(super) fn project_owner_catalog(
    device_registry: &SharedDeviceRegistryStore,
    root: &Path,
    owner: &PrincipalUplinkState,
    revision: u64,
    published_at_ms: u64,
) -> UplinkResult<CatalogPayload> {
    let mut catalog = project_domain_catalog(
        device_registry,
        root,
        &owner.loom_id,
        revision,
        published_at_ms,
        &owner.shared_device_ids,
    )?;
    for host in catalog.hosts.iter_mut().filter(|h| !h.is_local) {
        host.compute_epoch = owner
            .otter_compute
            .get(&host.host_id)
            .map(|g| g.compute_epoch());
    }
    Ok(catalog)
}

pub(crate) fn project_domain_catalog(
    device_registry: &SharedDeviceRegistryStore,
    control_plane_root: &Path,
    loom_id: &str,
    catalog_revision: u64,
    published_at_ms: u64,
    shared_device_ids: &BTreeSet<String>,
) -> UplinkResult<CatalogPayload> {
    if shared_device_ids.len() > 127
        || shared_device_ids.iter().any(|id| {
            id.is_empty() || id.len() > 128 || id.trim() != id || id.chars().any(char::is_control)
        })
    {
        return Err(err(400, "orch_uplink_input_invalid"));
    }
    let devices =
        hierarchy_devices(device_registry).map_err(|_| err(503, "orch_uplink_registry_busy"))?;
    let sync_summary = otter_sync::sync_summary(control_plane_root);
    let mut hosts = Vec::new();
    for device in devices {
        // Strict principal & consent boundary: never project unapproved or non-shared LAN peers.
        if !device.is_local
            && (device.address.trim().eq_ignore_ascii_case("otter://local")
                || device.otter_connected.is_none()
                || !shared_device_ids.contains(&device.id))
        {
            continue;
        }
        if hosts.len() >= 128 {
            return Err(err(400, "orch_uplink_input_invalid"));
        }
        let apps = if let Some(otter_connected) = device.otter_connected {
            let state_raw = sync_summary
                .device(&device.id)
                .filter(|_| otter_connected)
                .map(|s| s.execution_state.as_str())
                .unwrap_or(if otter_connected { "idle" } else { "offline" });
            vec![CatalogApp {
                app_id: "otter".to_owned(),
                display_name: "Otter".to_owned(),
                connected: otter_connected,
                execution_state: Some(sanitize_text(state_raw, 40, "idle")),
                can_execute: false,
            }]
        } else {
            Vec::new()
        };
        let connections = vec![CatalogConnection {
            kind: if device.is_local {
                "local".to_owned()
            } else {
                "device_session".to_owned()
            },
            state: if device.online {
                "active".to_owned()
            } else {
                "offline".to_owned()
            },
            online: Some(device.online),
            can_execute: false,
        }];
        hosts.push(CatalogHost {
            host_id: device.id.clone(),
            compute_epoch: None,
            identity_scope: if device.is_local {
                "loom_installation".to_owned()
            } else {
                "registry_record".to_owned()
            },
            name: sanitize_text(&device.name, 100, "Loom Host"),
            kind: kind_slug(device.kind).to_owned(),
            is_local: device.is_local,
            enabled: device.enabled,
            online: Some(device.online),
            last_seen_at: device.last_seen_at.filter(|&ts| ts > 0),
            apps,
            connections,
            can_execute: false,
        });
    }
    if hosts.iter().filter(|h| h.is_local).count() != 1 {
        return Err(err(500, "orch_uplink_local_host_missing"));
    }
    Ok(CatalogPayload {
        protocol: "loom.domain_catalog.v1".to_owned(),
        loom_id: loom_id.to_owned(),
        catalog_revision,
        published_at_ms,
        hosts,
    })
}
