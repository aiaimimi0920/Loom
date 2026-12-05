//! Watermark management never holds a target path; the authenticated receiver owns its profile.
mod model;
mod store;
pub(crate) use model::MAX_BODY;
pub(crate) use store::Store;

use crate::{ParsedHttpRequest, SharedDeviceRegistryStore};
use model::*;
use serde_json::json;

pub(crate) fn handle(
    request: &ParsedHttpRequest,
    path: &str,
    actor: Option<&str>,
    admin: bool,
    registry: &SharedDeviceRegistryStore,
) -> Option<anyhow::Result<(u16, String)>> {
    let report = path == "/v1/otter/watermark-report";
    let read = crate::path_id_with_suffix(path, "/v1/devices/", "/watermark");
    let write = crate::path_id_with_suffix(path, "/v1/devices/", "/watermark-requests");
    if !report && read.is_none() && write.is_none() {
        return None;
    }
    Some((|| {
        let mut store = registry
            .lock()
            .map_err(|_| anyhow::anyhow!("device registry unavailable"))?;
        let now = crate::unix_time_millis();
        let result = (|| {
            if request.method != if read.is_some() { "GET" } else { "POST" } {
                return Err((405, "watermark_method_not_allowed"));
            }
            if request.body.len() > MAX_BODY {
                return Err((413, "watermark_input_limit"));
            }
            if report {
                let actor = actor.ok_or((403, "watermark_device_required"))?;
                let (epoch, until) =
                    crate::otter_locale::report_authority(&store, request, actor, now)
                        .ok_or((403, "watermark_device_unavailable"))?;
                let mut view = store.watermarks.report(
                    actor,
                    epoch,
                    until,
                    serde_json::from_str(&request.body).map_err(|_| INVALID)?,
                    now,
                )?;
                view["loomId"] = json!(store.connection_info().loom_id);
                return Ok((200, view));
            }
            if !admin {
                return Err((403, "watermark_admin_required"));
            }
            let id = read.or(write).expect("scoped device route");
            let device = store
                .authorized_keyed_device(id)
                .map_err(|_| (403, "watermark_device_unavailable"))?;
            if read.is_some() {
                let (online, _) = crate::managed_device_online_state(&store, device, now);
                return Ok((
                    200,
                    store.watermarks.view(id, device.session_epoch, online, now),
                ));
            }
            let epoch = device.session_epoch;
            let input: Intent = serde_json::from_str(&request.body).map_err(|_| INVALID)?;
            let generation = input.receiver_generation.clone();
            let (code, receipt) = store.watermarks.submit(id, epoch, input, now)?;
            Ok((
                code,
                json!({
                    "protocol": PROTOCOL, "deviceId": id, "receiverGeneration": generation, "receipt": receipt
                }),
            ))
        })();
        match result {
            Ok((code, body)) => Ok((code, body.to_string())),
            Err((code, why)) => crate::structured_error(code, json!({"code":why,"message":why})),
        }
    })())
}
