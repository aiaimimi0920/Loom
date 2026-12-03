//! Wire structures, canonical signing payloads, and target resolution for peer pairing.
use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use std::net::ToSocketAddrs;

pub(super) const PAIR_CLOCK_WINDOW_MS: u64 = 60_000;
pub(super) const PENDING_TTL_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PairCard {
    pub(super) peer_id: String,
    pub(super) name: String,
    pub(super) origin: String,
    pub(super) public_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) certificate: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PairRequest {
    pub(super) card: PairCard,
    pub(super) nonce: String,
    pub(super) timestamp_ms: u64,
    pub(super) signature: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PairResponse {
    pub(super) status: String,
    pub(super) card: PairCard,
    pub(super) request_nonce: String,
    pub(super) timestamp_ms: u64,
    pub(super) signature: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ConnectInput {
    pub(super) target: String,
    #[serde(default)]
    pub(super) local_origin: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DecisionsInput {
    #[serde(default)]
    pub(super) approve_peer_ids: Vec<String>,
    #[serde(default)]
    pub(super) reject_peer_ids: Vec<String>,
}

pub(super) fn pair_request_message(card: &PairCard, nonce: &str, timestamp_ms: u64) -> Vec<u8> {
    format!(
        "loom.offline-peer.v1\npair-request\n{}\n{}\n{}\n{}\n{}\n{nonce}\n{timestamp_ms}",
        card.peer_id,
        card.name,
        card.origin,
        card.public_key,
        card.certificate.as_deref().unwrap_or("")
    )
    .into_bytes()
}

pub(super) fn pair_response_message(
    card: &PairCard,
    request_nonce: &str,
    timestamp_ms: u64,
) -> Vec<u8> {
    format!(
        "loom.offline-peer.v1\npair-response\n{request_nonce}\n{}\n{}\n{}\n{}\n{}\n{timestamp_ms}",
        card.peer_id,
        card.name,
        card.origin,
        card.public_key,
        card.certificate.as_deref().unwrap_or("")
    )
    .into_bytes()
}

pub(super) fn parse_target(raw: &str) -> PeerResult<(String, Option<PairCard>)> {
    let trimmed = raw.trim();
    if let Some(encoded) = trimmed.strip_prefix("loom-peer://v1.") {
        if encoded.is_empty() || encoded.len() > 12_288 {
            return Err(failure(400, "peer_invalid_invite_code"));
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| failure(400, "peer_invalid_invite_code"))?;
        let card: PairCard =
            serde_json::from_slice(&bytes).map_err(|_| failure(400, "peer_invalid_invite_code"))?;
        return Ok((card.origin.clone(), Some(card)));
    }
    let normalized = if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed.trim_end_matches('/').to_owned()
    } else if !trimmed.is_empty() && !trimmed.contains('/') {
        format!("https://{trimmed}")
    } else {
        return Err(failure(400, "peer_invalid_configuration"));
    };
    if !loom_protocol::projection::projection_origin_valid(&normalized) {
        return Err(failure(400, "peer_invalid_configuration"));
    }
    Ok((normalized, None))
}

pub(super) fn resolve_target_certificate(
    origin: &str,
    pinned: Option<&PairCard>,
) -> PeerResult<Option<String>> {
    if let Some(card) = pinned {
        return Ok(card.certificate.clone());
    }
    if !origin.starts_with("https://") {
        return Ok(None);
    }
    let policy = OutboundPolicy {
        allow_http_loopback: true,
        allow_private_networks: true,
        max_redirects: 0,
        ..OutboundPolicy::default()
    };
    let url =
        reqwest::Url::parse(origin).map_err(|_| failure(400, "peer_invalid_configuration"))?;
    validate_outbound_url(&url, &policy).map_err(|_| failure(400, "peer_invalid_configuration"))?;
    let host = url
        .host_str()
        .ok_or_else(|| failure(400, "peer_invalid_configuration"))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| failure(400, "peer_invalid_configuration"))?;
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|_| failure(502, "peer_unreachable"))?
        .next()
        .ok_or_else(|| failure(502, "peer_unreachable"))?;
    loom_local_channel::lan_tls::probe_lan_peer_certificate(addr, host)
        .map(Some)
        .map_err(|_| failure(502, "peer_unreachable"))
}
