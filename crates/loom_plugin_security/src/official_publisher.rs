//! The official publisher pin comes only from the reviewed Loom build inputs.
use loom_protocol::PublisherTrustRecord;
use serde::Deserialize;

use crate::{error::invalid_data, signing::decode_verifying_key, PluginSecurityError};

const RELEASE_DOCUMENT: &str = include_str!("official_publisher.json");
const PUBLISHER_ID: &str = "neuro.official";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublicPin {
    key_id: String,
    public_key: String,
}

/// Inspect the public release anchor without consulting any local trust store.
pub fn official_publisher_pin() -> Result<Option<PublisherTrustRecord>, PluginSecurityError> {
    parse_pin(RELEASE_DOCUMENT)
}

pub(super) fn parse_pin(
    document: &str,
) -> Result<Option<PublisherTrustRecord>, PluginSecurityError> {
    let Some(pin) = serde_json::from_str::<Option<PublicPin>>(document)? else {
        return Ok(None);
    };
    if pin.key_id.is_empty()
        || pin.key_id.len() > 128
        || !pin
            .key_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err(invalid_data("invalid Neuro official publisher key ID"));
    }
    if decode_verifying_key(&pin.public_key)?.is_weak() {
        return Err(invalid_data("weak Neuro official publisher public key"));
    }
    Ok(Some(PublisherTrustRecord {
        publisher_id: PUBLISHER_ID.to_owned(),
        key_id: pin.key_id,
        public_key: pin.public_key,
        revoked: false,
    }))
}

#[cfg(test)]
#[path = "official_publisher_tests.rs"]
mod tests;
