//! Admin requests target one approved device. Only that device's authenticated report can settle one.
mod model;
mod store;
use crate::{ParsedHttpRequest, SharedDeviceRegistryStore};
use model::*;
use serde_json::json;
pub(crate) use store::Store;

pub(crate) fn handle(
    request: &ParsedHttpRequest,
    path: &str,
    actor: Option<&str>,
    admin: bool,
    registry: &SharedDeviceRegistryStore,
) -> Option<anyhow::Result<(u16, String)>> {
    let report = path == "/v1/otter/shortcut-report";
    let target = crate::path_id_with_suffix(path, "/v1/devices/", "/shortcut-requests");
    if !report && target.is_none() {
        return None;
    }
    Some((|| {
        let mut store = registry
            .lock()
            .map_err(|_| anyhow::anyhow!("device registry unavailable"))?;
        let now = crate::unix_time_millis();
        let result = (|| {
            if request.method != "POST" {
                return Err((405, "shortcut_method_not_allowed"));
            }
            if request.body.len() > 16 * 1024 {
                return Err((413, "shortcut_input_limit"));
            }
            if report {
                let actor = actor.ok_or((403, "shortcut_device_required"))?;
                let (epoch, until) =
                    crate::otter_locale::report_authority(&store, request, actor, now)
                        .ok_or((403, "shortcut_device_unavailable"))?;
                let mut view = store.shortcuts.report(
                    actor,
                    epoch,
                    until,
                    serde_json::from_str(&request.body).map_err(|_| INVALID)?,
                    now,
                )?;
                view["loomId"] = json!(store.connection_info().loom_id);
                Ok((200, view))
            } else {
                if !admin {
                    return Err((403, "shortcut_admin_required"));
                }
                let id = target.expect("exact target");
                let epoch = store
                    .authorized_keyed_device(id)
                    .map_err(|_| (403, "shortcut_device_unavailable"))?
                    .session_epoch;
                store.shortcuts.submit(
                    id,
                    epoch,
                    serde_json::from_str(&request.body).map_err(|_| INVALID)?,
                    now,
                )
            }
        })();
        match result {
            Ok((code, body)) => Ok((code, body.to_string())),
            Err((code, why)) => crate::structured_error(code, json!({"code":why,"message":why})),
        }
    })())
}
#[cfg(test)]
mod tests;
