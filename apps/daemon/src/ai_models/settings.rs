use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::ModelError;

const DEFAULT_IDLE_SECONDS: u64 = 300;
const MAX_MODEL_LIST_LEN: usize = 1024;
const MAX_CAPABILITY_BINDINGS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    Local,
    #[default]
    Gateway,
    Auto,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Local {
    Managed { model: Option<String> },
    External { origin: String, model: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RouteTarget {
    LocalGguf,
    Gateway1,
    Gateway2,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum CapabilityModelBinding {
    Managed {
        model: String,
    },
    External {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<String>,
        model: String,
    },
    Gateway {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    Gateway2 {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
}

impl CapabilityModelBinding {
    pub(super) fn validate(&self) -> Result<(), ModelError> {
        match self {
            Self::Managed { model } => super::files::validate_name(model),
            Self::External { origin, model } => {
                if let Some(origin) = origin {
                    super::external::normalize_loopback_origin(origin)?;
                }
                validate_model_id(model)
            }
            Self::Gateway { model } | Self::Gateway2 { model } => {
                if let Some(model) = model {
                    validate_model_id(model)?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Settings {
    pub mode: Mode,
    pub local: Local,
    pub idle_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_route: Option<RouteTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_route: Option<RouteTarget>,
    #[serde(default)]
    pub gateway_models: Vec<String>,
    #[serde(default)]
    pub secondary_gateway_models: Vec<String>,
    #[serde(default)]
    pub external_models: Vec<String>,
    #[serde(default)]
    pub capability_models: BTreeMap<String, CapabilityModelBinding>,
}

pub(super) struct Configuration {
    pub settings: Settings,
    pub persisted: bool,
    pub legacy_token: Option<String>,
    pub local_epoch: u64,
}

pub(super) fn validate_model_id(model: &str) -> Result<(), ModelError> {
    let trimmed = model.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || model.contains(char::is_control) {
        return Err(ModelError::Invalid("model name is invalid"));
    }
    Ok(())
}

pub(super) fn validate_capability_id(qualified_id: &str) -> Result<(), ModelError> {
    let Some((publisher, package)) = qualified_id.split_once('/') else {
        return Err(ModelError::Invalid("capability qualifiedId is invalid"));
    };
    let valid_part = |part: &str| {
        !part.is_empty()
            && part.len() <= 128
            && !part.contains('/')
            && !part.contains("..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if !valid_part(publisher) || !valid_part(package) {
        return Err(ModelError::Invalid("capability qualifiedId is invalid"));
    }
    Ok(())
}

fn normalize_model_list(list: &mut Vec<String>) -> Result<(), ModelError> {
    if list.len() > MAX_MODEL_LIST_LEN {
        return Err(ModelError::Invalid("too many configured models"));
    }
    let mut deduped = Vec::with_capacity(list.len());
    for entry in list.drain(..) {
        validate_model_id(&entry)?;
        let trimmed = entry.trim().to_owned();
        if !deduped.contains(&trimmed) {
            deduped.push(trimmed);
        }
    }
    *list = deduped;
    Ok(())
}

impl Settings {
    pub(super) fn validate(&mut self) -> Result<(), ModelError> {
        if !(1..=86400).contains(&self.idle_seconds) {
            return Err(ModelError::Invalid("idleSeconds must be within 1–86400"));
        }
        match &mut self.local {
            Local::Managed { model } => {
                if let Some(model) = model {
                    super::files::validate_name(model)?;
                }
            }
            Local::External { origin, model } => {
                *origin = super::external::normalize_loopback_origin(origin)?;
                let trimmed = model.trim().to_owned();
                if !trimmed.is_empty() {
                    validate_model_id(&trimmed)?;
                }
                *model = trimmed;
            }
        }
        if self.primary_route.is_some() && self.fallback_route == self.primary_route {
            self.fallback_route = None;
        }
        normalize_model_list(&mut self.gateway_models)?;
        normalize_model_list(&mut self.secondary_gateway_models)?;
        normalize_model_list(&mut self.external_models)?;
        if self.capability_models.len() > MAX_CAPABILITY_BINDINGS {
            return Err(ModelError::Invalid("too many capability model bindings"));
        }
        for (qualified_id, binding) in &self.capability_models {
            validate_capability_id(qualified_id)?;
            binding.validate()?;
        }
        Ok(())
    }

    pub fn from_update(value: serde_json::Value, previous: &Self) -> Result<Self, ModelError> {
        let has_gateway_models = value.get("gatewayModels").is_some();
        let has_secondary_models = value.get("secondaryGatewayModels").is_some();
        let has_external_models = value.get("externalModels").is_some();
        let has_capability_models = value.get("capabilityModels").is_some();
        let mut next: Self = serde_json::from_value(value)
            .map_err(|_| ModelError::Invalid("invalid model routing settings"))?;
        if !has_gateway_models {
            next.gateway_models = previous.gateway_models.clone();
        }
        if !has_secondary_models {
            next.secondary_gateway_models = previous.secondary_gateway_models.clone();
        }
        if !has_external_models {
            next.external_models = previous.external_models.clone();
        }
        if !has_capability_models {
            next.capability_models = previous.capability_models.clone();
        }
        next.validate()?;
        Ok(next)
    }
}

impl Configuration {
    pub fn load(root: &Path) -> Result<Self, ModelError> {
        match std::fs::File::open(Self::path(root)) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(524_289).read_to_end(&mut bytes)?;
                if bytes.len() > 524_288 {
                    return Err(ModelError::Invalid("model settings are too large"));
                }
                let mut settings: Settings = serde_json::from_slice(&bytes)
                    .map_err(|_| ModelError::Invalid("invalid persisted model settings"))?;
                settings.validate()?;
                Ok(Self {
                    settings,
                    persisted: true,
                    legacy_token: None,
                    local_epoch: 0,
                })
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Self::from_env(|name| std::env::var(name).ok())
            }
            Err(error) => Err(error.into()),
        }
    }

    fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, ModelError> {
        let origin = get("LOOM_LOCAL_TRANSLATION_BASE_URL").filter(|s| !s.trim().is_empty());
        let mode = match get("LOOM_TRANSLATION_MODE")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .as_deref()
        {
            Some("local") => Mode::Local,
            Some("gateway") => Mode::Gateway,
            Some("auto" | "local-first") => Mode::Auto,
            None if origin.is_some() => Mode::Auto,
            None => Mode::Gateway,
            _ => {
                return Err(ModelError::Invalid(
                    "LOOM_TRANSLATION_MODE must be local, gateway, or auto",
                ))
            }
        };
        let legacy_token = get("LOOM_LOCAL_TRANSLATION_TOKEN");
        let local = match origin {
            Some(origin) => Local::External {
                origin,
                model: get("LOOM_LOCAL_TRANSLATION_MODEL")
                    .unwrap_or_else(|| "translation-local".into()),
            },
            None => Local::Managed { model: None },
        };
        Ok(Self {
            settings: Settings {
                mode,
                local,
                idle_seconds: DEFAULT_IDLE_SECONDS,
                primary_route: None,
                fallback_route: None,
                gateway_models: Vec::new(),
                secondary_gateway_models: Vec::new(),
                external_models: Vec::new(),
                capability_models: BTreeMap::new(),
            },
            persisted: false,
            legacy_token,
            local_epoch: 0,
        })
    }

    pub fn path(root: &Path) -> std::path::PathBuf {
        root.join("settings").join("ai-model-routing.json")
    }
}
