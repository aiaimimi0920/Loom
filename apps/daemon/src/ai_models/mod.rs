//! Daemon-owned model routing. Neither Desktop nor capability packages load models or keys.
mod broker;
mod download_catalog;
mod downloads;
pub(crate) mod external;
mod files;
pub(crate) mod images;
mod ocr_paragraphs;
mod process;
pub(crate) mod protocol_cache;
pub(crate) mod settings;
mod supervisor;
#[cfg(test)]
mod tests;
mod transfer;
mod translation_batch;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock, RwLockReadGuard};
use std::time::{Duration, Instant};

pub(crate) use broker::{chat, test_endpoint_chat, BrokerProvider};
use loom_gateway::{GatewayClient, GatewayClientConfig};
pub(crate) use protocol_cache::send_gateway_chat;
use serde_json::{json, Value};

use crate::ai_gateway::{AiChatCompletionOutcome, AiGatewayRelayError, AiGatewayService};
use settings::{
    validate_capability_id, CapabilityModelBinding, Configuration, Local, Mode, Settings,
};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ModelError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{0}")]
    Unavailable(&'static str),
    #[error("AI model storage or runtime I/O failed")]
    Io(#[from] std::io::Error),
    #[error("AI model settings could not be saved")]
    Persistence(#[source] anyhow::Error),
}

impl<T> From<std::sync::PoisonError<T>> for ModelError {
    fn from(_: std::sync::PoisonError<T>) -> Self {
        Self::Unavailable("AI model service is unavailable")
    }
}

pub(crate) struct ModelCenter {
    images: images::Service,
    root: PathBuf,
    configuration: RwLock<Configuration>,
    secondary_update: Mutex<()>,
    runtime: supervisor::LocalModelSupervisor,
    downloads: downloads::Downloads,
    protocol_cache: protocol_cache::GatewayProtocolCache,
    batches: translation_batch::TranslationBatchCoordinator,
    shutting_down: std::sync::atomic::AtomicBool,
}

impl ModelCenter {
    pub fn new(root: &Path) -> Result<Self, ModelError> {
        Ok(Self {
            images: images::Service::new(root),
            root: root.to_owned(),
            configuration: RwLock::new(Configuration::load(root)?),
            secondary_update: Mutex::new(()),
            runtime: Default::default(),
            downloads: Default::default(),
            protocol_cache: protocol_cache::GatewayProtocolCache::load(root),
            batches: Default::default(),
            shutting_down: false.into(),
        })
    }

    pub(crate) fn protocol_cache(&self) -> &protocol_cache::GatewayProtocolCache {
        &self.protocol_cache
    }

    pub fn summary(&self) -> Result<Value, ModelError> {
        let current = self.configuration.read()?;
        Ok(json!({
            "mode": current.settings.mode,
            "persisted": current.persisted,
            "localReady": self.local_ready(&current.settings.local),
            "runtime": self.runtime.status(Duration::from_secs(current.settings.idle_seconds))?,
        }))
    }

    pub fn management(&self) -> Result<Value, ModelError> {
        let current = self.configuration.read()?;
        Ok(json!({
            "settings": current.settings,
            "persisted": current.persisted,
            "localReady": self.local_ready(&current.settings.local),
            "secondaryGateway": external::secondary_status(&self.root, true),
            "runtimeAvailable": process::locate(&self.root).is_ok(),
            "nativeDownloadEngine": crate::asset_library::native_download_engine_available(),
            "runtime": self.runtime.status(Duration::from_secs(current.settings.idle_seconds))?,
            "models": files::list(&self.root)?,
            "recommendations": downloads::CATALOG,
            "runtimeDownloadAvailable": downloads::runtime_available(),
            "download": self.downloads.status()?,
        }))
    }

    pub fn update(&self, value: Value) -> Result<Value, ModelError> {
        {
            let mut current = self.configuration.write()?;
            let settings = Settings::from_update(value, &current.settings)?;
            if let Local::Managed { model: Some(name) } = &settings.local {
                files::model_path(&self.root, name)?;
            }
            for binding in settings.capability_models.values() {
                if let CapabilityModelBinding::Managed { model } = binding {
                    files::model_path(&self.root, model)?;
                }
            }
            crate::write_json_atomically(&Configuration::path(&self.root), &settings)
                .map_err(ModelError::Persistence)?;
            let old_model = match &current.settings.local {
                Local::Managed { model } => model.as_deref(),
                Local::External { .. } => None,
            };
            if settings.mode == Mode::Gateway
                || !matches!(&settings.local, Local::Managed { model } if model.as_deref() == old_model)
            {
                self.runtime.stop()?;
            }
            let local_epoch = current.local_epoch
                + u64::from(settings.mode == Mode::Local && current.settings.mode != Mode::Local);
            *current = Configuration {
                settings,
                persisted: true,
                legacy_token: None,
                local_epoch,
            };
        }
        self.management()
    }

    pub fn set_capability_model(
        &self,
        qualified_id: &str,
        binding: Option<CapabilityModelBinding>,
    ) -> Result<Value, ModelError> {
        validate_capability_id(qualified_id)?;
        {
            let mut current = self.configuration.write()?;
            let mut settings = current.settings.clone();
            match binding {
                Some(mut target) => {
                    if let CapabilityModelBinding::External {
                        origin: Some(ref mut raw),
                        ..
                    } = target
                    {
                        *raw = external::normalize_loopback_origin(raw)?;
                    }
                    target.validate()?;
                    if let CapabilityModelBinding::Managed { ref model } = target {
                        files::model_path(&self.root, model)?;
                    }
                    settings
                        .capability_models
                        .insert(qualified_id.to_owned(), target);
                }
                None => {
                    settings.capability_models.remove(qualified_id);
                }
            }
            settings.validate()?;
            crate::write_json_atomically(&Configuration::path(&self.root), &settings)
                .map_err(ModelError::Persistence)?;
            current.settings = settings;
            current.persisted = true;
        }
        self.management()
    }

    pub fn update_secondary_gateway(&self, value: Value) -> Result<Value, ModelError> {
        external::update_secondary_config(self, value)
    }

    pub fn sync_secondary_models(&self, value: Value) -> Result<Value, ModelError> {
        external::sync_secondary_models(self, value)
    }

    pub fn stop(&self) -> Result<(), ModelError> {
        let _routing = self.configuration.write()?;
        self.runtime.stop()
    }

    pub fn maintenance(&self) {
        self.images.prune();
        if let Ok(current) = self.configuration.read() {
            let _ = self
                .runtime
                .reap(Duration::from_secs(current.settings.idle_seconds));
        }
    }

    pub fn shutdown(&self) {
        self.shutting_down
            .store(true, std::sync::atomic::Ordering::Release);
        self.images.shutdown();
        let _ = self.stop();
        self.downloads.shutdown();
    }

    pub fn delete(&self, name: &str) -> Result<(), ModelError> {
        let mut current = self.configuration.write()?;
        let path = files::model_path(&self.root, name)?;
        self.runtime.stop_if_model(name)?;
        let mut next = current.settings.clone();
        let selected = matches!(&next.local, Local::Managed { model: Some(active) } if active.eq_ignore_ascii_case(name));
        if selected {
            next.local = Local::Managed { model: None };
        }
        next.capability_models.retain(|_, binding| {
            !matches!(binding, CapabilityModelBinding::Managed { model } if model.eq_ignore_ascii_case(name))
        });
        let changed =
            selected || next.capability_models.len() != current.settings.capability_models.len();
        if changed && current.persisted {
            let settings_path = Configuration::path(&self.root);
            crate::write_json_atomically(&settings_path, &next).map_err(ModelError::Persistence)?;
            // Persist first so an interruption cannot leave a binding to a deleted file.
            if let Err(remove_error) = std::fs::remove_file(path) {
                if let Err(restore_error) =
                    crate::write_json_atomically(&settings_path, &current.settings)
                {
                    // The last committed snapshot no longer contains the bindings.
                    current.settings = next;
                    return Err(ModelError::Persistence(restore_error.context(format!(
                        "restore model bindings after failed file removal: {remove_error}"
                    ))));
                }
                return Err(remove_error.into());
            }
        } else {
            std::fs::remove_file(path)?;
        }
        current.settings = next;
        Ok(())
    }

    pub fn start_download(&self, value: Value) -> Result<Value, ModelError> {
        self.downloads.start(&self.root, value)?;
        self.downloads.status()
    }

    pub fn pause_download(&self, id: &str, paused: bool) -> Result<Value, ModelError> {
        self.downloads.pause(id, paused)?;
        self.downloads.status()
    }

    pub fn cancel_download(&self, id: &str, discard: bool) -> Result<Value, ModelError> {
        self.downloads.cancel(id, discard)?;
        self.downloads.status()
    }

    fn local_ready(&self, local: &Local) -> bool {
        match local {
            Local::Managed { model: Some(model) } => {
                files::model_path(&self.root, model).is_ok() && process::locate(&self.root).is_ok()
            }
            Local::Managed { model: None } => false,
            Local::External { origin, model } => {
                !model.trim().is_empty() && GatewayClientConfig::new_loopback(origin).is_ok()
            }
        }
    }

    fn local_chat_target(
        &self,
        payload: &Value,
        local_target: &Local,
        legacy_token: Option<String>,
        current: RwLockReadGuard<'_, Configuration>,
        budget: Duration,
    ) -> Result<AiChatCompletionOutcome, AiGatewayRelayError> {
        let deadline = Instant::now() + budget;
        let mut payload = payload.clone();
        let Some(object) = payload.as_object_mut() else {
            return Err(AiGatewayRelayError::InvalidRequest(
                "JSON object required".into(),
            ));
        };
        let mut lease = None;
        let external;
        match local_target {
            Local::Managed { model: Some(name) } => {
                let path = files::model_path(&self.root, name)
                    .map_err(|_| ModelError::Unavailable("selected GGUF model is unavailable"))?;
                let runtime = process::locate(&self.root)?;
                lease = Some(self.runtime.begin(
                    &runtime,
                    &path,
                    name,
                    budget.saturating_sub(Duration::from_secs(5)),
                )?);
                object.insert("model".into(), json!("loom-local"));
                external = None;
            }
            Local::Managed { model: None } => {
                return Err(ModelError::Unavailable("no local model is configured").into())
            }
            Local::External { origin, model } => {
                let effective_model = if !model.trim().is_empty() {
                    model.as_str()
                } else if let Some(requested_model) = object
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                {
                    requested_model
                } else {
                    return Err(
                        ModelError::Unavailable("no local endpoint model is configured").into(),
                    );
                };
                let chosen = effective_model.to_owned();
                object.insert("model".into(), json!(chosen));
                let stored = external::load_legacy_local_token(&self.root)?;
                external = Some((origin.clone(), stored.or(legacy_token)));
            }
        }
        drop(current);
        let config = match (&lease, external) {
            (Some(lease), None) => {
                let (origin, token, remaining) = lease.connect(deadline)?;
                loopback(origin)?
                    .with_auth_token(token)
                    .with_timeout(remaining)
            }
            (None, Some((origin, token))) => {
                let mut config = loopback(origin)?
                    .with_timeout(deadline.saturating_duration_since(Instant::now()));
                if let Some(token) = token {
                    if token.len() > 4096 {
                        return Err(ModelError::Invalid("external local token is too large").into());
                    }
                    config = config.with_auth_token(token);
                }
                config
            }
            _ => unreachable!("one local endpoint was selected"),
        };
        let client = GatewayClient::new(config)
            .map_err(|_| ModelError::Unavailable("could not initialize local inference client"))?;
        let (response, request_id) = client
            .chat_completion(&payload)
            .map_err(|_| ModelError::Unavailable("local inference request failed"))?;
        let content = response
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or(ModelError::Unavailable("local assistant content is empty"))?
            .to_owned();
        let model = payload["model"]
            .as_str()
            .expect("local model name was set")
            .to_owned();
        Ok(AiChatCompletionOutcome {
            response,
            model,
            content,
            request_id,
        })
    }

    fn chat_for_plugin(
        &self,
        gateway: &dyn AiGatewayService,
        mut payload: Value,
        requested: Option<&str>,
        plugin_id: Option<&str>,
    ) -> Result<(AiChatCompletionOutcome, &'static str), AiGatewayRelayError> {
        if !payload
            .get("messages")
            .and_then(Value::as_array)
            .is_some_and(|messages| !messages.is_empty())
        {
            return Err(AiGatewayRelayError::InvalidRequest(
                "messages must be a non-empty array".into(),
            ));
        }
        let mut current = self.configuration.read().map_err(ModelError::from)?;
        if self
            .shutting_down
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(ModelError::Unavailable("Loom is shutting down").into());
        }
        let gateway_call = |payload, limit| {
            gateway
                .chat_completion_limited(payload, limit)
                .map(|result| (result, "gateway"))
        };
        let local_call = |result| (result, "local");

        if let Some(binding) =
            plugin_id.and_then(|id| current.settings.capability_models.get(id).cloned())
        {
            if let Some(bound) = broker::try_capability_binding(
                self,
                gateway,
                &mut payload,
                binding,
                requested,
                current,
            ) {
                return bound;
            }
            current = self.configuration.read().map_err(ModelError::from)?;
        }

        if let Some(primary) = current.settings.primary_route {
            if requested == Some("gateway") {
                drop(current);
                return gateway_call(payload, Some(Duration::from_secs(60)));
            }
            return broker::execute_dual_route(self, gateway, payload, primary, requested, current);
        }

        let selected = mode(current.settings.mode, requested);
        if selected == Mode::Auto && !current.persisted {
            if let Local::External { origin, model } = &current.settings.local {
                loopback(origin.clone())?;
                if model.trim().is_empty()
                    || model.len() > 256
                    || current
                        .legacy_token
                        .as_ref()
                        .is_some_and(|token| token.len() > 4096)
                {
                    return Err(
                        ModelError::Invalid("legacy local model configuration is invalid").into(),
                    );
                }
            }
        }
        let target = current.settings.local.clone();
        let legacy = current.legacy_token.clone();
        match selected {
            Mode::Local => self
                .local_chat_target(&payload, &target, legacy, current, Duration::from_secs(60))
                .map(local_call),
            Mode::Auto if self.local_ready(&target) => {
                let epoch = current.local_epoch;
                let deadline = Instant::now() + Duration::from_secs(60);
                match self.local_chat_target(
                    &payload,
                    &target,
                    legacy,
                    current,
                    Duration::from_secs(35),
                ) {
                    Ok(result) => Ok(local_call(result)),
                    Err(error) => {
                        if !gateway.status().configured || !self.allow_auto_gateway(epoch)? {
                            return Err(error);
                        }
                        let limit = deadline
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_secs(25));
                        if limit.is_zero() {
                            return Err(error);
                        }
                        gateway_call(payload, Some(limit))
                    }
                }
            }
            Mode::Gateway | Mode::Auto => {
                drop(current);
                gateway_call(payload, requested.map(|_| Duration::from_secs(60)))
            }
        }
    }

    fn allow_auto_gateway(&self, local_epoch: u64) -> Result<bool, ModelError> {
        let current = self.configuration.read()?;
        Ok(!self
            .shutting_down
            .load(std::sync::atomic::Ordering::Acquire)
            && current.settings.mode != Mode::Local
            && current.local_epoch == local_epoch)
    }

    pub fn models(&self, gateway: &dyn AiGatewayService) -> Result<Value, AiGatewayRelayError> {
        let current = self.configuration.read().map_err(ModelError::from)?;
        let settings = &current.settings;
        if settings.mode != Mode::Gateway && self.local_ready(&settings.local) {
            let model = match &settings.local {
                Local::Managed { .. } => "loom-local",
                Local::External { model, .. } => model,
            };
            return Ok(json!({"object": "list", "data": [{"object": "model", "id": model}]}));
        }
        if settings.mode == Mode::Local {
            return Ok(json!({"object": "list", "data": []}));
        }
        drop(current);
        gateway.list_models()
    }
}

fn mode(default: Mode, requested: Option<&str>) -> Mode {
    match requested {
        Some("local") => Mode::Local,
        Some("gateway") => Mode::Gateway,
        _ => default,
    }
}

fn loopback(origin: String) -> Result<GatewayClientConfig, ModelError> {
    Ok(GatewayClientConfig::new_loopback(origin)
        .map_err(|_| ModelError::Invalid("external origin must be an IP loopback origin"))?
        .without_proxy())
}
