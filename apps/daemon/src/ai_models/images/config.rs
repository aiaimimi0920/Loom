//! Image-specific authorization. Endpoint credentials stay in their existing Gateway slots.
use super::*;
use crate::ai_models::{external, settings::Mode, ModelError};
use loom_gateway::{classify_gateway_origin, GatewayOriginKind};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Channel {
    #[default]
    Gateway1,
    Gateway2,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Grant {
    version: u8,
    nonce: String,
    pub enabled: bool,
    // Keep the old selection visible for review, but never reactivate it by URL equality.
    #[serde(default)]
    suspended: bool,
    pub channel: Channel,
    pub model: String,
    pub timeout_seconds: u64,
    #[serde(default)]
    pub polish_model: String,
    #[serde(default, rename = "operations", skip_serializing)]
    _legacy_operations: Vec<String>,
    origin: Option<String>,
    allow_local_admin: bool,
    devices: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Update {
    expected_config_id: String,
    enabled: bool,
    channel: Channel,
    model: String,
    timeout_seconds: u64,
    #[serde(default)]
    pub polish_model: String,
    #[serde(default, rename = "operations")]
    _legacy_operations: Vec<String>,
    allow_local_admin: bool,
    allowed_device_ids: Vec<String>,
}

pub(super) struct Snapshot {
    origins: [Option<String>; 2],
    has_token: [bool; 2],
    local_only: bool,
    local_epoch: u64,
}

impl Snapshot {
    pub fn read(
        gateway: &SharedAiGateway,
        center: &ModelCenter,
        management: bool,
    ) -> Checked<Self> {
        let current = center.configuration.read().map_err(|_| UNAVAILABLE)?;
        let first = gateway.status();
        // Poll, discovery and preflight do not need to unlock a secondary credential.
        let second = external::secondary_status(&center.root, management);
        Ok(Self {
            origins: [
                first.base_url,
                second["base_url"]
                    .as_str()
                    .filter(|url| classify_gateway_origin(url).is_ok())
                    .map(str::to_owned),
            ],
            has_token: [first.has_token, second["has_token"] == true],
            local_only: current.settings.mode == Mode::Local,
            local_epoch: current.local_epoch,
        })
    }

    fn reason(&self, channel: Channel) -> Option<&'static str> {
        let Some(url) = self.origins[channel as usize].as_ref() else {
            return Some("gateway_unconfigured");
        };
        match classify_gateway_origin(url) {
            Err(_) => Some("gateway_unconfigured"),
            Ok(kind) if self.local_only && kind != GatewayOriginKind::Loopback => {
                Some("local_only")
            }
            _ => None,
        }
    }

    pub fn client(
        &self,
        channel: Channel,
        gateway: &SharedAiGateway,
        center: &ModelCenter,
    ) -> Checked<GatewayClient> {
        if let Some(reason) = self.reason(channel) {
            return Err((403, reason));
        }
        let current = center.configuration.read().map_err(|_| UNAVAILABLE)?;
        let (origin, client) = match channel {
            Channel::Gateway1 => gateway.primary_image_client(),
            Channel::Gateway2 => {
                external::secondary_image_client(&center.root).map_err(|_| UNAVAILABLE)?
            }
        }
        .ok_or(UNAVAILABLE)?;
        if Some(&origin) != self.origins[channel as usize].as_ref()
            || current.local_epoch != self.local_epoch
            || (current.settings.mode == Mode::Local
                && client.origin_kind() != GatewayOriginKind::Loopback)
        {
            return Err(CHANGED);
        }
        Ok(client)
    }
}

fn path(root: &Path) -> std::path::PathBuf {
    root.join("settings").join("ai-image-permissions.json")
}

impl Grant {
    pub fn read(root: &Path) -> Checked<Self> {
        let file = match std::fs::File::open(path(root)) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    version: 1,
                    nonce: Uuid::new_v4().to_string(),
                    enabled: false,
                    suspended: false,
                    channel: Channel::Gateway1,
                    model: String::new(),
                    timeout_seconds: 180,
                    origin: None,
                    polish_model: String::new(),
                    _legacy_operations: Vec::new(),
                    allow_local_admin: false,
                    devices: BTreeMap::new(),
                });
            }
            Err(_) => return Err(UNAVAILABLE),
        };
        let mut bytes = vec![];
        file.take(65537)
            .read_to_end(&mut bytes)
            .map_err(|_| UNAVAILABLE)?;
        if bytes.len() > 65536 {
            return Err(UNAVAILABLE);
        }
        let result: Self = serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)?;
        result.validate().map_err(|_| UNAVAILABLE)?;
        Ok(result)
    }

    fn validate(&self) -> Checked<()> {
        if self.version != 1
            || Uuid::parse_str(&self.nonce).is_err()
            || !(1..=300).contains(&self.timeout_seconds)
            || self.devices.len() > 128
            || !self.polish_model.is_empty()
                && (self.polish_model != self.polish_model.trim()
                    || super::super::settings::validate_model_id(&self.polish_model).is_err())
            || self.enabled
                && (self.model.is_empty()
                    || !self.allow_local_admin && self.devices.is_empty()
                    || self
                        .origin
                        .as_ref()
                        .is_none_or(|url| classify_gateway_origin(url).is_err()))
            || (self.enabled || !self.model.is_empty())
                && (self.model != self.model.trim()
                    || super::super::settings::validate_model_id(&self.model).is_err())
        {
            return Err(INVALID);
        }
        Ok(())
    }

    pub fn allows(&self, caller: &Caller) -> bool {
        self.enabled
            && match caller {
                Caller::Admin => self.allow_local_admin,
                Caller::Device { id, binding, .. } => self.devices.get(id) == Some(binding),
            }
    }

    pub fn allows_upload(&self, caller: &Caller) -> bool {
        !self.suspended && self.allows(caller)
    }

    fn suspend(&mut self, root: &Path) -> Result<(), ModelError> {
        let mut next = self.clone();
        next.nonce = Uuid::new_v4().to_string();
        next.suspended = true;
        // A crash between this write and the endpoint commit must leave uploads disabled.
        crate::write_json_atomically(&path(root), &next).map_err(ModelError::Persistence)?;
        *self = next;
        Ok(())
    }

    pub fn id(&self, endpoints: &Snapshot, boot: &str) -> String {
        // Including both slots prevents stale management pages approving a replaced destination.
        let version = json!([
            boot,
            self.nonce,
            endpoints.origins,
            endpoints.local_epoch,
            endpoints.local_only
        ]);
        crate::sha256_bytes(version.to_string().as_bytes())
    }

    fn management_id(
        &self,
        endpoints: &Snapshot,
        boot: &str,
        registry: &crate::DeviceRegistryStore,
    ) -> String {
        let mut identity = self.id(endpoints, boot);
        for device in registry.devices.values() {
            if let Ok(Caller::Device { id, binding }) = Caller::device(device) {
                identity.push_str(&json!([id, binding]).to_string());
            }
        }
        crate::sha256_bytes(identity.as_bytes())
    }

    pub fn reason(&self, endpoints: &Snapshot) -> Option<&'static str> {
        endpoints.reason(self.channel).or_else(|| {
            (self.enabled
                && (self.suspended || endpoints.origins[self.channel as usize] != self.origin))
                .then_some("gateway_changed")
        })
    }

    pub fn view(
        &self,
        endpoints: &Snapshot,
        boot: &str,
        caller: Option<&Caller>,
        devices: &SharedDeviceRegistryStore,
    ) -> Checked<Value> {
        let reason = self.reason(endpoints);
        let enabled = self.enabled && reason.is_none();
        let authorized = enabled && caller.is_none_or(|caller| self.allows(caller));
        let index = self.channel as usize;
        let mut view = json!({
            "version":1,"configId":self.id(endpoints,boot),"channel":self.channel,
            "configured":endpoints.origins[index].is_some(),"baseUrl":endpoints.origins[index],
            "model":self.model,"authorized":authorized,"reason":reason,
            "polishModel":self.polish_model,
            "timeoutSeconds":self.timeout_seconds,"verification":"unverified",
            "trialOnly":true,"limits":wire::limits()
        });
        if caller.is_none() {
            let registry = devices.lock().map_err(|_| UNAVAILABLE)?;
            view["configId"] = json!(self.management_id(endpoints, boot, &registry));
            view["granted"] = json!(self.enabled);
            let mut rows = vec![];
            let mut allowed = vec![];
            for device in registry.devices.values() {
                let Ok(caller) = Caller::device(device) else {
                    continue;
                };
                rows.push(json!({"deviceId":device.id,"name":device.name}));
                if self.allows(&caller) {
                    allowed.push(&device.id);
                }
            }
            view["devices"] = json!(rows);
            view["allowedDeviceIds"] = json!(allowed);
            view["allowLocalAdmin"] = json!(self.allow_local_admin);
            view["enabled"] = json!(enabled);
            view["hasToken"] = json!(endpoints.has_token[index]);
            view["origins"] =
                json!({"gateway1":endpoints.origins[0],"gateway2":endpoints.origins[1]});
        }
        Ok(view)
    }

    pub fn replace(
        &mut self,
        update: Update,
        endpoints: &Snapshot,
        center: &ModelCenter,
        devices: &SharedDeviceRegistryStore,
    ) -> Checked<()> {
        let registry = devices.lock().map_err(|_| UNAVAILABLE)?;
        if self.management_id(endpoints, &center.images.boot, &registry)
            != update.expected_config_id
        {
            return Err(CHANGED);
        }
        let mut bindings = BTreeMap::new();
        if update.enabled {
            if let Some(reason) = endpoints.reason(update.channel) {
                return Err((403, reason));
            }
            for id in update.allowed_device_ids {
                let device = registry.devices.get(&id).ok_or(DENIED)?;
                let Caller::Device { binding, .. } = Caller::device(device)? else {
                    return Err(DENIED);
                };
                if bindings.insert(id, binding).is_some() {
                    return Err(INVALID);
                }
            }
        }
        drop(registry);
        let next = Self {
            version: 1,
            nonce: Uuid::new_v4().to_string(),
            enabled: update.enabled,
            suspended: false,
            channel: update.channel,
            model: update.model,
            timeout_seconds: update.timeout_seconds,
            polish_model: update.polish_model,
            _legacy_operations: Vec::new(),
            origin: endpoints.origins[update.channel as usize].clone(),
            allow_local_admin: update.enabled && update.allow_local_admin,
            devices: bindings,
        };
        next.validate()?;
        crate::write_json_atomically(&path(&center.root), &next).map_err(|_| UNAVAILABLE)?;
        *self = next;
        center.images.jobs.revoke();
        Ok(())
    }
}

impl ModelCenter {
    /// A startup override (e.g. LOOM_GATEWAY_BASE_URL) can change the destination
    /// without going through either settings writer. Check before exposing the service.
    pub(crate) fn reconcile_image_origin(&self, primary: Option<&str>) -> Result<(), ModelError> {
        let mut locked = self.images.grant.lock()?;
        // An unreadable grant already disables image access, not unrelated chat services.
        let Ok(grant) = locked.as_mut() else {
            return Ok(());
        };
        if grant.enabled && !grant.suspended {
            let secondary;
            let actual = match grant.channel {
                Channel::Gateway1 => primary,
                Channel::Gateway2 => {
                    secondary = external::secondary_status(&self.root, false);
                    secondary["base_url"].as_str()
                }
            };
            if grant.origin.as_deref() != actual {
                grant.suspend(&self.root)?;
            }
        }
        Ok(())
    }

    pub(crate) fn changing_primary_image_origin(
        &self,
        previous: Option<&str>,
        next: Option<&str>,
        token_changed: bool,
    ) -> Result<impl Drop + '_, ModelError> {
        self.lock_image_origin(Channel::Gateway1, previous != next, token_changed)
    }

    pub(in crate::ai_models) fn changing_secondary_image_origin(
        &self,
        enabled: bool,
        url: &str,
        token_changed: bool,
    ) -> Result<impl Drop + '_, ModelError> {
        // The secondary writer mutex already excludes other modifications here.
        let previous = external::secondary_status(&self.root, false);
        self.lock_image_origin(
            Channel::Gateway2,
            previous["base_url"].as_str() != enabled.then_some(url),
            token_changed,
        )
    }

    fn lock_image_origin(
        &self,
        channel: Channel,
        changed: bool,
        token_changed: bool,
    ) -> Result<impl Drop + '_, ModelError> {
        // Same lock order as image management: grant before configuration / primary endpoint.
        // Keep this guard until the caller has published both disk and in-memory changes.
        let mut locked = self.images.grant.lock()?;
        if changed {
            let grant = locked
                .as_mut()
                .map_err(|_| ModelError::Unavailable("Image permissions are unavailable"))?;
            if grant.channel == channel && grant.enabled && !grant.suspended {
                grant.suspend(&self.root)?;
            } else {
                // Management IDs cover both URLs, even when the changed slot isn't selected.
                grant.nonce = Uuid::new_v4().to_string();
            }
            self.images.jobs.revoke();
        } else if token_changed {
            if let Ok(grant) = locked.as_mut() {
                if grant.channel == channel {
                    // A submit still decoding is not in the queue yet. Invalidate its snapshot too.
                    grant.nonce = Uuid::new_v4().to_string();
                    self.images.jobs.revoke();
                }
            }
        }
        Ok(locked)
    }
}
