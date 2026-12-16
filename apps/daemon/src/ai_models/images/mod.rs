//! Explicit loopback-only image access. Neither a chat session nor installing an Art is a grant.
mod config;
mod jobs;
mod polish;
#[cfg(test)]
mod tests;
mod wire;

use super::ModelCenter;
use crate::{ManagedDevice, ParsedHttpRequest, SharedAiGateway, SharedDeviceRegistryStore};
use config::{Channel, Grant, Snapshot};
use loom_gateway::{GatewayClient, GatewayError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{atomic::Ordering, Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub(crate) const SUBMIT: &str = "/v1/ai/images/submit";
pub(crate) const POLISH: &str = "/v1/ai/images/polish";
const MAX_POLISH_BODY: usize = 16 * 1024 * 1024 + 65536;

pub(crate) fn upload_limit(method: &str, path: &str) -> Option<usize> {
    match (method, path) {
        ("POST", SUBMIT) => Some(MAX_BODY),
        ("POST", POLISH) => Some(MAX_POLISH_BODY),
        _ => None,
    }
}
const POLL: &str = "/v1/ai/images/poll";
const CANCEL: &str = "/v1/ai/images/cancel";
const CAPS: &str = "/v1/ai/images/capabilities";
const CONFIG: &str = "/v1/ai/images/config";
const MODELS: &str = "/v1/ai/images/models";
pub(crate) const MAX_BODY: usize = 32 * 1024 * 1024 + 64 * 1024;
type Failure = (u16, &'static str);
type Checked<T> = Result<T, Failure>;
const UNAVAILABLE: Failure = (503, "image_service_unavailable");
const INVALID: Failure = (400, "image_invalid_request");
const DENIED: Failure = (403, "image_permission_denied");
const CHANGED: Failure = (409, "image_config_changed");
const BUSY: Failure = (429, "image_capacity");
const TIMEOUT: Failure = (504, "image_timeout");

pub(crate) fn device_route(method: &str, path: &str) -> bool {
    matches!(
        (method, path),
        ("GET", CAPS) | ("POST", SUBMIT | POLISH | POLL | CANCEL)
    )
}

pub(super) struct Service {
    boot: String,
    grant: Mutex<Checked<Grant>>,
    jobs: jobs::Jobs,
    polishing: std::sync::atomic::AtomicBool,
}

impl Service {
    pub fn new(root: &Path) -> Self {
        Self {
            boot: Uuid::new_v4().to_string(),
            grant: Mutex::new(Grant::read(root)),
            jobs: Default::default(),
            polishing: Default::default(),
        }
    }

    pub fn prune(&self) {
        self.jobs.prune();
    }

    pub fn shutdown(&self) {
        self.jobs.revoke();
    }

    fn grant(&self) -> Checked<Grant> {
        self.grant.lock().map_err(|_| UNAVAILABLE)?.clone()
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Caller {
    Admin,
    Device { id: String, binding: String },
}

impl Caller {
    fn device(device: &ManagedDevice) -> Checked<Self> {
        let public_key = device.public_key.as_deref().ok_or(DENIED)?;
        if !device.enabled || device.approval != "approved" || !device.otter_connected {
            return Err(DENIED);
        }
        let identity = format!("{}:{}", device.session_epoch, public_key);
        Ok(Self::Device {
            id: device.id.clone(),
            binding: crate::sha256_bytes(identity.as_bytes()),
        })
    }
}

// The header-only check cannot take the model routing lock or wait for disk I/O.
// The device registry is already held by HTTP admission; use try_lock to avoid lock inversion.
pub(crate) fn admit_upload(
    gateway: &SharedAiGateway,
    device: Option<&ManagedDevice>,
) -> Checked<()> {
    let center = gateway.model_center().ok_or(UNAVAILABLE)?;
    let caller = device.map_or(Ok(Caller::Admin), Caller::device)?;
    let grant = center.images.grant.try_lock().map_err(|_| UNAVAILABLE)?;
    if !grant
        .as_ref()
        .map_err(|_| UNAVAILABLE)?
        .allows_upload(&caller)
    {
        return Err(DENIED);
    }
    Ok(())
}

struct Access {
    caller: Caller,
    session_hash: Option<String>,
}

impl Access {
    fn authenticated(
        request: &ParsedHttpRequest,
        actor: Option<&str>,
        admin: bool,
        devices: &SharedDeviceRegistryStore,
    ) -> Checked<Self> {
        if let Some(id) = actor {
            let token = request.authorization_credential("Device").ok_or(DENIED)?;
            let hash = crate::sha256_bytes(token.as_bytes());
            let guard = devices.lock().map_err(|_| UNAVAILABLE)?;
            let device = guard.devices.get(id).ok_or(DENIED)?;
            let session = guard.sessions.get(&hash).ok_or(DENIED)?;
            if session.device_id != id
                || session.session_epoch != device.session_epoch
                || session.expires_at_ms <= crate::unix_time_millis()
                || session.revoked.load(Ordering::Acquire)
            {
                return Err(DENIED);
            }
            let caller = Caller::device(device)?;
            Ok(Self {
                caller,
                session_hash: Some(hash),
            })
        } else if admin && request.authorization_credential("Bearer").is_some() {
            Ok(Self {
                caller: Caller::Admin,
                session_hash: None,
            })
        } else {
            Err(DENIED)
        }
    }

    fn recheck(
        &self,
        gateway: &SharedAiGateway,
        center: &ModelCenter,
        devices: &SharedDeviceRegistryStore,
        reviewed: bool,
        config_id: &str,
    ) -> Checked<(Snapshot, Channel)> {
        if center.shutting_down.load(Ordering::Acquire) {
            return Err(UNAVAILABLE);
        }
        self.review(devices, reviewed)?;
        // Read the nonce and origin as one snapshot; never hold either lock during HTTP.
        let locked = center.images.grant.lock().map_err(|_| UNAVAILABLE)?;
        let grant = locked.as_ref().map_err(|_| UNAVAILABLE)?;
        let endpoints = Snapshot::read(gateway, center, false)?;
        if !grant.allows_upload(&self.caller)
            || grant.reason(&endpoints).is_some()
            || grant.id(&endpoints, &center.images.boot) != config_id
        {
            return Err(CHANGED);
        }
        Ok((endpoints, grant.channel))
    }

    fn review(&self, devices: &SharedDeviceRegistryStore, reviewed: bool) -> Checked<()> {
        // Standalone loopback Otter enforces its own local policy before explicit submission.
        let Caller::Device { id, .. } = &self.caller else {
            return Ok(());
        };
        let guard = devices.lock().map_err(|_| UNAVAILABLE)?;
        let device = guard.devices.get(id).ok_or(DENIED)?;
        let session = guard
            .sessions
            .get(self.session_hash.as_ref().ok_or(DENIED)?)
            .ok_or(DENIED)?;
        let now = crate::unix_time_millis();
        if Caller::device(device)? != self.caller
            || session.device_id != *id
            || session.session_epoch != device.session_epoch
            || session.expires_at_ms <= now
            || session.revoked.load(Ordering::Acquire)
        {
            return Err(DENIED);
        }
        let required = guard
            .pin_interactions
            .image_review_required(id, device.session_epoch, now)
            .ok_or((403, "image_privacy_policy_unavailable"))?;
        if required && !reviewed {
            return Err((403, "image_redaction_required"));
        }
        Ok(())
    }
}

pub(crate) fn route(
    request: &ParsedHttpRequest,
    actor: Option<&str>,
    auth_token: &str,
    gateway: &SharedAiGateway,
    devices: &SharedDeviceRegistryStore,
) -> Option<anyhow::Result<(u16, Arc<String>)>> {
    if !request.path.starts_with("/v1/ai/images/") {
        return None;
    }
    // Console cookies can manage a grant, but must never become an Otter task credential.
    let admin = if matches!(request.path.as_str(), CONFIG | MODELS) {
        request.has_admin_credential(auth_token)
    } else {
        request.has_bearer(auth_token)
    };
    Some(match handle(request, actor, admin, gateway, devices) {
        Ok(body) => Ok((200, body)),
        Err((status, code)) => crate::structured_error(status, json!({"code":code,"message":code}))
            .map(|(status, body)| (status, Arc::new(body))),
    })
}

fn handle(
    request: &ParsedHttpRequest,
    actor: Option<&str>,
    admin: bool,
    gateway: &SharedAiGateway,
    devices: &SharedDeviceRegistryStore,
) -> Checked<Arc<String>> {
    let path = request.path.as_str();
    let method = request.method.as_str();
    if request.body.len() > upload_limit(method, path).unwrap_or(64 * 1024) {
        return Err((413, "image_input_too_large"));
    }
    let center = gateway.model_center().ok_or(UNAVAILABLE)?;
    if center.shutting_down.load(Ordering::Acquire) {
        return Err(UNAVAILABLE);
    }
    let service = &center.images;
    if matches!(path, CONFIG | MODELS) {
        if !admin {
            return Err(DENIED);
        }
        if !matches!((method, path), ("POST", MODELS) | ("GET" | "PUT", CONFIG)) {
            return Err(INVALID);
        }
        if path == MODELS {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Probe {
                channel: Channel,
            }
            let probe: Probe = serde_json::from_str(&request.body).map_err(|_| INVALID)?;
            let client =
                Snapshot::read(gateway, center, false)?.client(probe.channel, gateway, center)?;
            let models = client
                .list_models_with_timeout(Duration::from_secs(15))
                .map_err(upstream)?;
            let data: Vec<_> = super::external::extract_model_ids(&models)
                .into_iter()
                .map(|id| json!({"id":id}))
                .collect();
            return Ok(Arc::new(json!({"data":data}).to_string()));
        }
        let mut locked = service.grant.lock().map_err(|_| UNAVAILABLE)?;
        let grant = locked.as_mut().map_err(|_| UNAVAILABLE)?;
        let endpoints = Snapshot::read(gateway, center, true)?;
        match (method, path) {
            ("GET", CONFIG) => (),
            ("PUT", CONFIG) => grant.replace(
                serde_json::from_str(&request.body).map_err(|_| INVALID)?,
                &endpoints,
                center,
                devices,
            )?,
            _ => return Err(INVALID),
        }
        return Ok(Arc::new(
            grant
                .view(&endpoints, &service.boot, None, devices)?
                .to_string(),
        ));
    }
    if !device_route(method, path) {
        return Err((404, "image_unknown_route"));
    }
    let access = Access::authenticated(request, actor, admin, devices)?;
    let grant = service.grant()?;
    let endpoints = Snapshot::read(gateway, center, false)?;
    if path == CAPS {
        return Ok(Arc::new(
            grant
                .view(&endpoints, &service.boot, Some(&access.caller), devices)?
                .to_string(),
        ));
    }
    if !grant.allows(&access.caller) {
        return Err(DENIED);
    }
    if let Some(reason) = grant.reason(&endpoints) {
        return Err((403, reason));
    }
    let config_id = grant.id(&endpoints, &service.boot);
    if path == POLISH {
        return polish::execute(
            &request.body,
            &access,
            &grant,
            &config_id,
            gateway,
            center,
            devices,
        );
    }
    if path == SUBMIT {
        let input = wire::decode(&request.body, &grant, &config_id, |reviewed| {
            access.review(devices, reviewed)
        })?;
        return service
            .jobs
            .submit(input, access, config_id, gateway, devices);
    }
    let id = wire::query(&request.body)?;
    service
        .jobs
        .lookup(access.caller, id, &config_id, path == CANCEL)
}

fn upstream(error: GatewayError) -> Failure {
    match error {
        GatewayError::HttpStatus { status: 401, .. } => (502, "image_gateway_unauthenticated"),
        GatewayError::HttpStatus { status: 403, .. } => (502, "image_gateway_forbidden"),
        GatewayError::HttpStatus { status: 429, .. } => (502, "image_gateway_rate_limited"),
        GatewayError::HttpStatus {
            status: 408 | 504, ..
        } => TIMEOUT,
        GatewayError::HttpStatus {
            status: 404 | 405 | 501,
            ..
        } => (502, "image_route_unavailable"),
        GatewayError::Http(e) if e.is_timeout() => TIMEOUT,
        GatewayError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => TIMEOUT,
        GatewayError::InvalidImageRequest("image authorization changed") => CHANGED,
        GatewayError::InvalidImageRequest(_) => INVALID,
        GatewayError::ResponseTooLarge(_) => (502, "image_result_too_large"),
        GatewayError::MalformedResponse(_) | GatewayError::Json(_) => {
            (502, "image_invalid_response")
        }
        _ => (502, "image_gateway_unavailable"),
    }
}
