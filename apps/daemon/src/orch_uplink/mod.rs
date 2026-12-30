//! Principal-scoped Loom -> NAccount -> Orchestrator installation registration
//! and read-only signed domain catalog uplink with receipt-first ACK recovery.

mod client;
mod compute;
pub(crate) use compute::restore;
mod direct_connect;
mod identity;
mod otter;
pub(crate) use otter::{route_device, ROUTE as OTTER_COMPUTE};
mod projection;
mod state;

#[cfg(test)]
mod tests;

use anyhow::Result;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

use crate::{naccount, structured_error, ParsedHttpRequest, SharedDeviceRegistryStore};

#[derive(Debug)]
pub(crate) struct UplinkError {
    pub status: u16,
    pub code: &'static str,
}

pub(crate) type UplinkResult<T> = std::result::Result<T, UplinkError>;

pub(crate) const fn err(status: u16, code: &'static str) -> UplinkError {
    UplinkError { status, code }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnrollRequest {
    audience: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    rotate_key: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublishRequest {
    #[serde(default)]
    shared_device_ids: Option<BTreeSet<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SharedDevicesRequest {
    shared_device_ids: BTreeSet<String>,
}

fn parse_body<T: for<'de> Deserialize<'de>>(raw: &str) -> UplinkResult<T> {
    if raw.trim().is_empty() {
        serde_json::from_str("{}").map_err(|_| err(400, "orch_uplink_input_invalid"))
    } else {
        serde_json::from_str(raw).map_err(|_| err(400, "orch_uplink_input_invalid"))
    }
}

fn finish(res: UplinkResult<Value>) -> Result<(u16, String)> {
    match res {
        Ok(val) => Ok((200, serde_json::to_string(&val)?)),
        Err(e) => structured_error(e.status, json!({ "code": e.code, "message": e.code })),
    }
}

pub(crate) fn route_admin(
    request: &ParsedHttpRequest,
    route_path: &str,
    device_registry: &SharedDeviceRegistryStore,
    control_plane_root: &Path,
) -> Option<Result<(u16, String)>> {
    if !route_path.starts_with("/v1/orch-uplink/") {
        return None;
    }
    let outcome = match (request.method.as_str(), route_path) {
        ("GET", "/v1/orch-uplink/otter-compute") => {
            otter::status(control_plane_root, device_registry)
        }
        ("POST", "/v1/orch-uplink/otter-compute") => parse_body(&request.body)
            .and_then(|input| otter::change(control_plane_root, device_registry, input)),
        ("GET", "/v1/orch-uplink/compute-status") => compute::status(control_plane_root),
        ("POST", "/v1/orch-uplink/compute-update") => {
            parse_body(&request.body).and_then(|input| compute::update(control_plane_root, input))
        }
        ("POST", "/v1/orch-uplink/compute-enable") => {
            parse_body(&request.body).and_then(|input| compute::enable(control_plane_root, input))
        }
        ("POST", "/v1/orch-uplink/compute-prepare") => {
            parse_body(&request.body).and_then(|input| compute::prepare(control_plane_root, input))
        }
        ("POST", "/v1/orch-uplink/compute-disable") => {
            parse_body(&request.body).and_then(|input| compute::disable(control_plane_root, input))
        }
        ("GET", "/v1/orch-uplink/status") => match naccount::current_session(control_plane_root) {
            Ok(Some(s)) => state::read_principal_state(control_plane_root, &s.issuer, &s.principal)
                .map(|st| state::status_json(st.as_ref(), true)),
            Ok(None) => Ok(state::status_json(None, false)),
            Err(e) => Err(err(e.status, e.code)),
        },
        ("PUT", "/v1/orch-uplink/shared-devices") => (|| {
            let input: SharedDevicesRequest = parse_body(&request.body)?;
            let _guard = client::UPLINK_LOCK
                .lock()
                .map_err(|_| err(503, "orch_uplink_busy"))?;
            if input.shared_device_ids.len() > 127
                || input
                    .shared_device_ids
                    .iter()
                    .any(|id| id.trim().is_empty() || id.len() > 128)
            {
                return Err(err(400, "orch_uplink_input_invalid"));
            }
            let s = naccount::current_session(control_plane_root)
                .map_err(|e| err(e.status, e.code))?
                .ok_or_else(|| err(401, "naccount_signed_out"))?;
            let mut current =
                state::read_principal_state(control_plane_root, &s.issuer, &s.principal)?
                    .ok_or_else(|| err(409, "orch_uplink_not_enrolled"))?;
            current.shared_device_ids = input.shared_device_ids;
            let saved = state::write_principal_state(control_plane_root, current)?;
            Ok(state::status_json(Some(&saved), true))
        })(),
        ("POST", "/v1/orch-uplink/enroll") => (|| {
            let input: EnrollRequest = parse_body(&request.body)?;
            client::enroll(
                control_plane_root,
                &input.audience,
                input.label.as_deref(),
                input.rotate_key,
            )
        })(),
        ("POST", "/v1/orch-uplink/connect") => (|| {
            let input: EnrollRequest = parse_body(&request.body)?;
            direct_connect::connect(
                control_plane_root,
                &input.audience,
                input.label.as_deref(),
                input.rotate_key,
                device_registry,
                None,
            )
        })(),
        ("POST", "/v1/orch-uplink/publish") => (|| {
            let input: PublishRequest = parse_body(&request.body)?;
            let _guard = client::UPLINK_LOCK
                .lock()
                .map_err(|_| err(503, "orch_uplink_busy"))?;
            client::publish_locked(
                control_plane_root,
                device_registry,
                input.shared_device_ids,
                None,
            )
        })(),
        ("POST", "/v1/orch-uplink/reconcile") => {
            if !request.body.trim().is_empty() && request.body.trim() != "{}" {
                Err(err(400, "orch_uplink_input_invalid"))
            } else {
                client::reconcile(control_plane_root)
            }
        }
        ("POST", "/v1/orch-uplink/disconnect") => (|| {
            let _guard = client::UPLINK_LOCK
                .lock()
                .map_err(|_| err(503, "orch_uplink_busy"))?;
            match naccount::current_session(control_plane_root) {
                Ok(Some(s)) => {
                    if let Ok(Some(st)) =
                        state::read_principal_state(control_plane_root, &s.issuer, &s.principal)
                    {
                        direct_connect::stop_worker(&st.loom_id);
                        compute::stop(control_plane_root);
                        otter::stop(control_plane_root);
                    }
                    state::remove_principal_state(control_plane_root, &s.issuer, &s.principal)
                        .map(|()| state::status_json(None, true))
                }
                Ok(None) => Ok(state::status_json(None, false)),
                Err(e) => Err(err(e.status, e.code)),
            }
        })(),
        _ => return None,
    };
    Some(finish(outcome))
}
