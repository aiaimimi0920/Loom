//! The management API queues intent; only an authenticated receiver reports applied policy.
#[path = "otter_pin_interaction_store.rs"]
mod store;
use crate::{ParsedHttpRequest, SharedDeviceRegistryStore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub(crate) use store::Store;

pub(crate) const REPORT: &str = "/v1/otter/pin-interaction-report";
pub(crate) const LIMIT: usize = 8 * 1024;
const PROTOCOL: &str = "neuro.otter.pin-interaction.v2";
const MAX_REVISION: u64 = (1 << 53) - 1;
const TTL: u64 = 10_000;
type Failure = (u16, &'static str);
const INVALID: Failure = (400, "pin_interaction_input_invalid");
type Checked<T> = Result<T, Failure>;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Action {
    #[default]
    Minify,
    CopyAndClose,
    Close,
    ToggleActualSize,
    None,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Policy {
    double_click_action: Action,
    // Both report and intent must carry the choice. Never accept a missing
    // privacy switch as a request to disable it.
    force_redaction: bool,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Report {
    protocol: String,
    receiver_id: String,
    receiver_generation: Option<String>,
    revision: u64,
    policy: Policy,
    supported_double_click_actions: Vec<Action>,
    result: Option<Receipt>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Intent {
    expected_revision: u64,
    policy: Policy,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    request_id: String,
    expected_revision: u64,
    receiver_generation: String,
    expires_at: u64,
    valid_for_ms: u64,
    policy: Policy,
}
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    request_id: String,
    status: String,
    code: String,
    applied_revision: Option<u64>,
}

fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}

pub(crate) fn handle(
    req: &ParsedHttpRequest,
    path: &str,
    actor: Option<&str>,
    admin: bool,
    registry: &SharedDeviceRegistryStore,
) -> Option<anyhow::Result<(u16, String)>> {
    let report = path == REPORT;
    let target = crate::path_id_with_suffix(path, "/api/v1/otter/devices/", "/pin-interaction");
    if !report && target.is_none() {
        return None;
    }
    Some((|| {
        let mut store = registry
            .lock()
            .map_err(|_| anyhow::anyhow!("device registry unavailable"))?;
        let now = crate::unix_time_millis();
        let result: Checked<(u16, Value)> = (|| {
            if req.body.len() > LIMIT {
                return Err((413, "pin_interaction_input_limit"));
            }
            if report {
                if req.method != "POST" {
                    return Err((405, "pin_interaction_method_not_allowed"));
                }
                let actor = actor.ok_or((403, "pin_interaction_device_required"))?;
                let (epoch, until) = crate::otter_locale::report_authority(&store, req, actor, now)
                    .ok_or((403, "pin_interaction_device_unavailable"))?;
                let loom = store.connection_info().loom_id;
                let input = serde_json::from_str(&req.body).map_err(|_| INVALID)?;
                return store
                    .pin_interactions
                    .report(&loom, actor, epoch, until, input, now)
                    .map(|body| (200, body));
            }
            if !admin {
                return Err((403, "pin_interaction_admin_required"));
            }
            let id = target.expect("exact management route");
            let epoch = store
                .authorized_keyed_device(id)
                .map_err(|_| (403, "pin_interaction_device_unavailable"))?
                .session_epoch;
            match req.method.as_str() {
                "GET" => Ok((200, store.pin_interactions.view(id, epoch, now))),
                "PUT" => {
                    let intent = serde_json::from_str(&req.body).map_err(|_| INVALID)?;
                    // The console fences a view across process restarts as well
                    // as revisions. Keep the documented JSON request unchanged.
                    if let Some((_, query)) = req.path.split_once('?') {
                        let generation = query
                            .strip_prefix("receiverGeneration=")
                            .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                            .ok_or(INVALID)?;
                        if !store
                            .pin_interactions
                            .matches_generation(id, epoch, generation)
                        {
                            return Err((409, "pin_interaction_receiver_changed"));
                        }
                    }
                    store
                        .pin_interactions
                        .submit(id, epoch, intent, now)
                        .map(|view| (202, view))
                }
                _ => Err((405, "pin_interaction_method_not_allowed")),
            }
        })();
        match result {
            Ok((status, body)) => Ok((status, body.to_string())),
            Err((status, code)) => {
                crate::structured_error(status, json!({"code":code,"message":code}))
            }
        }
    })())
}

#[cfg(test)]
#[path = "otter_pin_interaction_tests.rs"]
mod tests;
