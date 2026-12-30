use super::super::projection::project_domain_catalog;
use super::{active_state, now_ms, os_slug, SharedDeviceRegistryStore};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) fn execute_loom_task(
    loom_id: &str,
    payload: &Value,
    device_registry: &SharedDeviceRegistryStore,
    root: &Path,
) -> (bool, String, String) {
    let unsupported = || (false, "Unsupported Loom action".to_owned(), "{}".to_owned());
    if payload["kind"] != "app_action" || payload["app_id"] != "loom" {
        return unsupported();
    }
    match payload["action"].as_str().unwrap_or_default() {
        "status" => {
            let out = json!({
                "ok": true,
                "loomId": loom_id,
                "os": os_slug(),
            });
            (true, "Loom status collected".to_owned(), out.to_string())
        }
        "devices" | "list_devices" | "catalog" => {
            let Some(s) = active_state(root, loom_id) else {
                return unsupported();
            };
            match project_domain_catalog(
                device_registry,
                root,
                loom_id,
                s.last_confirmed_revision,
                now_ms(),
                &s.shared_device_ids,
            ) {
                Ok(cat) => (
                    true,
                    format!("Listed {} Loom host(s)", cat.hosts.len()),
                    serde_json::to_string(&cat).unwrap_or_else(|_| "{}".to_owned()),
                ),
                Err(e) => (
                    false,
                    format!("Catalog projection failed: {}", e.code),
                    "{}".to_owned(),
                ),
            }
        }
        _ => unsupported(),
    }
}
