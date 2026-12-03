//! Local desktop contract with Otter Native's `static-export-policy.json`.
//! No device identifier, user-supplied path, executable or network endpoint is accepted.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mark {
    enabled: bool,
    pattern: String,
    position: u8,
    angle: i16,
    step: [u32; 2],
    size: u8,
    rgb: u32,
    opacity: u8,
}
impl Default for Mark {
    fn default() -> Self {
        Self {
            enabled: false,
            pattern: "Otter".into(),
            position: 4,
            angle: -30,
            step: [240, 144],
            size: 32,
            rgb: 0xffffff,
            opacity: 65,
        }
    }
}
impl Mark {
    fn validate(&self) -> Result<(), String> {
        let mut tail = self.pattern.as_str();
        if tail.trim().is_empty()
            || tail.encode_utf16().count() > 256
            || tail.chars().any(char::is_control)
            || self.position > 5
            || !(-45..=45).contains(&self.angle)
            || !self.step.iter().all(|n| (48..=1_000_000).contains(n))
            || !(8..=96).contains(&self.size)
            || self.rgb > 0xffffff
            || !(5..=80).contains(&self.opacity)
        {
            return Err("Invalid Otter watermark settings".into());
        }
        while let Some(i) = tail.find(['{', '}']) {
            let Some((key, rest)) = tail[i..].strip_prefix('{').and_then(|s| s.split_once('}'))
            else {
                return Err("Invalid Otter watermark placeholder".into());
            };
            if !matches!(
                key,
                "date" | "time" | "timestamp" | "width" | "height" | "sourceApp"
            ) {
                return Err("Unknown Otter watermark placeholder".into());
            }
            tail = rest;
        }
        Ok(())
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Policy {
    watermark: bool,
    template: Option<Mark>,
}

#[derive(Serialize)]
pub(super) struct Snapshot {
    mark: Mark,
    // Opaque exact UTF-8 before-image. Never trust a client revision as file contents.
    revision: Option<String>,
}
fn decode(revision: Option<String>) -> Result<Snapshot, String> {
    let policy: Policy = revision
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let mut mark = policy.template.unwrap_or_default();
    mark.validate()?;
    mark.enabled = policy.watermark;
    Ok(Snapshot { mark, revision })
}
fn encode(mut mark: Mark) -> Result<String, String> {
    mark.validate()?;
    let watermark = std::mem::take(&mut mark.enabled);
    serde_json::to_string(&Policy {
        watermark,
        template: Some(mark),
    })
    .map_err(|e| e.to_string())
}
#[cfg(windows)]
#[path = "otter_watermark_store.rs"]
mod store;

#[tauri::command]
pub(super) fn read_otter_watermark() -> Result<Snapshot, String> {
    #[cfg(windows)]
    {
        store::read(&store::profile()?)
    }
    #[cfg(not(windows))]
    {
        Err("Otter Native watermark settings require Windows".into())
    }
}
#[tauri::command]
pub(super) fn save_otter_watermark(
    mark: Mark,
    revision: Option<String>,
) -> Result<Snapshot, String> {
    #[cfg(windows)]
    {
        store::save(&store::profile()?, revision, mark)
    }
    #[cfg(not(windows))]
    {
        let _ = (mark, revision);
        Err("Otter Native watermark settings require Windows".into())
    }
}
