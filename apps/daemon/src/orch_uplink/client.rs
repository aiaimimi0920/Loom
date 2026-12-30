use loom_security::network::{secure_client, OutboundPolicy};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::naccount;
use crate::SharedDeviceRegistryStore;

use super::identity::InstallationIdentity;
use super::projection::project_owner_catalog;
use super::state::{
    read_principal_state, write_principal_state, PendingPublication, PrincipalUplinkState,
};
use super::{err, UplinkError, UplinkResult};

pub(super) static UPLINK_LOCK: Mutex<()> = Mutex::new(());

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(crate) fn validate_audience(raw: &str) -> UplinkResult<String> {
    let parsed =
        reqwest::Url::parse(raw.trim()).map_err(|_| err(400, "orch_uplink_audience_invalid"))?;
    let allow_loopback = cfg!(test) || naccount::is_loopback_issuer_active();
    let is_loopback = parsed.scheme() == "http"
        && parsed.host_str() == Some("127.0.0.1")
        && parsed.port().is_some();
    // IP literals bypass the client's policy-aware DNS resolver.
    if parsed.scheme() == "https"
        && parsed.host_str().is_some_and(|h| {
            h.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok()
        })
    {
        loom_security::network::validate_outbound_url(&parsed, &OutboundPolicy::default())
            .map_err(|_| err(400, "orch_uplink_audience_invalid"))?;
    }
    if (parsed.scheme() != "https" && !(allow_loopback && is_loopback))
        || parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(err(400, "orch_uplink_audience_invalid"));
    }
    Ok(parsed.origin().ascii_serialization())
}

pub(super) fn orch_http_client(audience: &str) -> UplinkResult<Client> {
    let allow_http_loopback = audience.starts_with("http://127.0.0.1:");
    secure_client(
        "Loom-OrchUplink/1",
        Duration::from_secs(10),
        OutboundPolicy {
            allow_http_loopback,
            allow_private_networks: false,
            allowed_domains: vec![],
            max_redirects: 0,
        },
    )
    .map_err(|_| err(503, "orch_uplink_network_unavailable"))
}

pub(super) fn send_orch_json(
    client: &Client,
    method: &str,
    url: &str,
    raw_body: String,
) -> std::result::Result<(u16, Value), UplinkError> {
    let req = match method {
        "POST" => client.post(url),
        "PUT" => client.put(url),
        _ => return Err(err(400, "orch_uplink_method_invalid")),
    }
    .header("Content-Type", "application/json")
    .body(raw_body);
    let response = req
        .send()
        .map_err(|_| err(503, "orch_uplink_transport_unconfirmed"))?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    response
        .take(65_537)
        .read_to_end(&mut bytes)
        .map_err(|_| err(503, "orch_uplink_transport_unconfirmed"))?;
    if bytes.len() > 65_536 {
        return Err(err(502, "orch_uplink_response_invalid"));
    }
    let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or_else(|_| json!({}));
    Ok((status, parsed))
}

fn map_naccount_err(e: naccount::Error) -> UplinkError {
    err(e.status, e.code)
}

fn next_monotonic_proof_ms(previous: u64) -> u64 {
    now_ms().max(previous.saturating_add(1))
}

pub(crate) fn enroll(
    root: &Path,
    audience_raw: &str,
    label_raw: Option<&str>,
    rotate_key: bool,
) -> UplinkResult<Value> {
    let _guard = UPLINK_LOCK
        .lock()
        .map_err(|_| err(503, "orch_uplink_busy"))?;
    let audience = validate_audience(audience_raw)?;
    let session = naccount::current_session(root)
        .map_err(map_naccount_err)?
        .ok_or_else(|| err(401, "naccount_signed_out"))?;
    let prior = read_principal_state(root, &session.issuer, &session.principal)?;
    let default_label = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Loom Host".to_owned());
    let label: String = label_raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_label)
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if label.trim().is_empty() {
        return Err(err(400, "orch_uplink_label_invalid"));
    }
    let identity = InstallationIdentity::load_or_create(
        root,
        &session.issuer,
        &session.principal,
        rotate_key,
    )?;
    let mut proof_clock = prior.as_ref().map(|p| p.last_proof_at_ms).unwrap_or(0);

    let bind_ts = next_monotonic_proof_ms(proof_clock);
    proof_clock = bind_ts;
    let bind_nonce = InstallationIdentity::random_nonce();
    let (_, bind_res) = naccount::loom_call(root, "POST", "/api/loom/v1/bindings", |active| {
        let proof = identity
            .bind_proof(
                &active.issuer,
                &active.client_id,
                &active.principal,
                &label,
                bind_ts,
                &bind_nonce,
            )
            .map_err(|e| naccount::error(e.status, e.code))?;
        Ok(Some(json!({
            "publicKey": identity.public_key,
            "label": label,
            "permission": "register_only",
            "proof": proof,
        })))
    })
    .map_err(map_naccount_err)?;
    if bind_res["loomId"].as_str() != Some(identity.loom_id.as_str())
        || bind_res["status"].as_str() != Some("active")
    {
        return Err(err(502, "orch_uplink_bind_mismatch"));
    }

    let grant_ts = next_monotonic_proof_ms(proof_clock);
    let grant_nonce = InstallationIdentity::random_nonce();
    let grant_path = format!("/api/loom/v1/bindings/{}/grants", identity.loom_id);
    let (active_session, grant_res) = naccount::loom_call(root, "POST", &grant_path, |active| {
        let proof = identity
            .grant_proof(
                &active.issuer,
                &active.client_id,
                &active.principal,
                &audience,
                grant_ts,
                &grant_nonce,
            )
            .map_err(|e| naccount::error(e.status, e.code))?;
        Ok(Some(json!({ "proof": proof })))
    })
    .map_err(map_naccount_err)?;

    let ticket = grant_res["ticket"]
        .as_str()
        .filter(|t| t.len() == 43)
        .ok_or_else(|| err(502, "orch_uplink_grant_invalid"))?;
    let binding_version = grant_res["bindingVersion"]
        .as_u64()
        .filter(|&v| v > 0)
        .ok_or_else(|| err(502, "orch_uplink_grant_invalid"))?;
    let enrollment_generation = grant_res["enrollmentGeneration"]
        .as_u64()
        .filter(|&v| v > 0)
        .ok_or_else(|| err(502, "orch_uplink_grant_invalid"))?;
    let expected_endpoint = format!("{audience}/v1/loom/enroll");
    if grant_res["audience"].as_str() != Some(audience.as_str())
        || grant_res["loomId"].as_str() != Some(identity.loom_id.as_str())
        || grant_res["enrollmentEndpoint"].as_str() != Some(expected_endpoint.as_str())
    {
        return Err(err(502, "orch_uplink_grant_invalid"));
    }

    // Single-shot consume: never replay a ticket if Orchestrator transport is uncertain.
    let consume_sig = identity.consume_signature(&active_session.issuer, &audience, ticket)?;
    let enroll_body = serde_json::to_string(&json!({
        "ticket": ticket,
        "signature": consume_sig,
    }))
    .map_err(|_| err(500, "orch_uplink_serialize_failed"))?;
    let client = orch_http_client(&audience)?;
    let (status, enroll_res) = send_orch_json(&client, "POST", &expected_endpoint, enroll_body)?;
    if status != 200 {
        return Err(match status {
            403 => err(403, "orch_uplink_enroll_denied"),
            409 => err(409, "orch_uplink_enroll_conflict"),
            _ => err(503, "orch_uplink_enroll_unconfirmed"),
        });
    }
    let workspace = enroll_res["workspace"]
        .as_str()
        .filter(|w| w.len() == 64 && w.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .ok_or_else(|| err(502, "orch_uplink_enroll_invalid"))?
        .to_owned();
    if enroll_res["loomId"].as_str() != Some(identity.loom_id.as_str())
        || enroll_res["canExecute"].as_bool() != Some(false)
    {
        return Err(err(502, "orch_uplink_enroll_invalid"));
    }

    let preserved_shared = prior
        .filter(|p| p.loom_id == identity.loom_id && p.audience == audience)
        .map(|p| p.shared_device_ids)
        .unwrap_or_default();
    let saved = write_principal_state(
        root,
        PrincipalUplinkState {
            issuer: active_session.issuer,
            principal: active_session.principal,
            audience,
            loom_id: identity.loom_id,
            public_key: identity.public_key,
            label,
            workspace: Some(workspace),
            binding_version,
            enrollment_generation,
            enrolled_at_ms: now_ms(),
            last_proof_at_ms: grant_ts,
            shared_device_ids: preserved_shared,
            last_confirmed_revision: 0,
            pending_publication: None,
            halted_reason: None,
            ws_url: None,
            node_token: None,
            can_execute: false,
            local_compute: None,
            otter_compute: Default::default(),
        },
    )?;
    Ok(super::state::status_json(Some(&saved), true))
}

fn reconcile_locked(
    root: &Path,
    mut state: PrincipalUplinkState,
    identity: &InstallationIdentity,
) -> UplinkResult<(PrincipalUplinkState, Value)> {
    if let Some(reason) = state.halted_reason.clone() {
        return Err(err(
            409,
            if reason.contains("403") {
                "orch_uplink_revoked_or_denied"
            } else {
                "orch_uplink_halted"
            },
        ));
    }
    let Some(pending) = state.pending_publication.clone() else {
        let rev = state.last_confirmed_revision;
        return Ok((
            state,
            json!({
                "status": "idle",
                "lastConfirmedRevision": rev,
                "recoveredViaReceipt": false,
                "resentPublish": false,
            }),
        ));
    };
    let workspace = state
        .workspace
        .clone()
        .ok_or_else(|| err(409, "orch_uplink_not_enrolled"))?;
    let client = orch_http_client(&state.audience)?;
    let receipt_url = format!(
        "{}/w/{workspace}/v1/looms/{}/receipt",
        state.audience, state.loom_id
    );
    let receipt_body = identity.receipt_envelope(
        &state.audience,
        &workspace,
        state.binding_version,
        state.enrollment_generation,
        pending.catalog_revision,
        &pending.submission_digest,
    )?;
    let (r_status, r_json) = send_orch_json(&client, "POST", &receipt_url, receipt_body)?;
    if r_status == 200 && r_json["recorded"].as_bool() == Some(true) {
        state.last_confirmed_revision = pending.catalog_revision;
        state.pending_publication = None;
        let saved = write_principal_state(root, state)?;
        return Ok((
            saved,
            json!({
                "status": "confirmed",
                "catalogRevision": pending.catalog_revision,
                "recoveredViaReceipt": true,
                "resentPublish": false,
            }),
        ));
    }
    if r_status == 403 || r_status == 409 {
        state.pending_publication = None;
        state.halted_reason = Some(format!("receipt_rejected_{r_status}"));
        write_principal_state(root, state)?;
        return Err(err(
            r_status,
            if r_status == 403 {
                "orch_uplink_revoked_or_denied"
            } else {
                "orch_uplink_conflict"
            },
        ));
    }
    if r_status != 404 {
        return Err(err(503, "orch_uplink_receipt_unconfirmed"));
    }

    // 404 means either Orchestrator did not commit before drop or receipt preview is disabled:
    // idempotently resend the exact persisted signed envelope without minting a new revision.
    let publish_url = format!(
        "{}/w/{workspace}/v1/looms/{}/publish",
        state.audience, state.loom_id
    );
    let (p_status, p_json) = send_orch_json(&client, "PUT", &publish_url, pending.raw_body)?;
    if p_status == 200 && p_json["recorded"].as_bool() == Some(true) {
        state.last_confirmed_revision = pending.catalog_revision;
        state.pending_publication = None;
        let saved = write_principal_state(root, state)?;
        return Ok((
            saved,
            json!({
                "status": "confirmed",
                "catalogRevision": pending.catalog_revision,
                "recoveredViaReceipt": false,
                "resentPublish": true,
            }),
        ));
    }
    if p_status == 403 || p_status == 409 {
        state.pending_publication = None;
        state.halted_reason = Some(format!("publish_rejected_{p_status}"));
        write_principal_state(root, state)?;
        return Err(err(
            p_status,
            if p_status == 403 {
                "orch_uplink_revoked_or_denied"
            } else {
                "orch_uplink_conflict"
            },
        ));
    }
    Err(err(503, "orch_uplink_ack_unconfirmed"))
}

#[cfg(test)]
pub(crate) fn reconcile_for_test(
    root: &Path,
    state: PrincipalUplinkState,
    identity: &InstallationIdentity,
) -> UplinkResult<(PrincipalUplinkState, Value)> {
    reconcile_locked(root, state, identity)
}

pub(crate) fn reconcile(root: &Path) -> UplinkResult<Value> {
    let _guard = UPLINK_LOCK
        .lock()
        .map_err(|_| err(503, "orch_uplink_busy"))?;
    let session = naccount::current_session(root)
        .map_err(map_naccount_err)?
        .ok_or_else(|| err(401, "naccount_signed_out"))?;
    let state = read_principal_state(root, &session.issuer, &session.principal)?
        .ok_or_else(|| err(409, "orch_uplink_not_enrolled"))?;
    let identity =
        InstallationIdentity::load_or_create(root, &session.issuer, &session.principal, false)?;
    if identity.loom_id != state.loom_id {
        return Err(err(409, "orch_uplink_identity_changed"));
    }
    let (_, out) = reconcile_locked(root, state, &identity)?;
    Ok(out)
}

pub(super) fn publish_locked(
    root: &Path,
    device_registry: &SharedDeviceRegistryStore,
    shared_override: Option<BTreeSet<String>>,
    expected: Option<(&str, u64)>,
) -> UplinkResult<Value> {
    let session = naccount::current_session(root)
        .map_err(map_naccount_err)?
        .ok_or_else(|| err(401, "naccount_signed_out"))?;
    let mut state = read_principal_state(root, &session.issuer, &session.principal)?
        .ok_or_else(|| err(409, "orch_uplink_not_enrolled"))?;
    if expected.is_some_and(|(id, generation)| {
        !state.can_execute || state.loom_id != id || state.enrollment_generation != generation
    }) {
        return Err(err(409, "orch_uplink_identity_changed"));
    }
    let identity =
        InstallationIdentity::load_or_create(root, &session.issuer, &session.principal, false)?;
    if identity.loom_id != state.loom_id {
        return Err(err(409, "orch_uplink_identity_changed"));
    }
    if state.pending_publication.is_some() {
        let (reconciled, _) = reconcile_locked(root, state, &identity)?;
        state = reconciled;
    } else if state.halted_reason.is_some() {
        return Err(err(409, "orch_uplink_halted"));
    }
    if let Some(shared) = shared_override {
        state.shared_device_ids = shared;
    }
    let workspace = state
        .workspace
        .clone()
        .ok_or_else(|| err(409, "orch_uplink_not_enrolled"))?;
    let next_revision = state.last_confirmed_revision + 1;
    let published_at_ms = now_ms().max(state.enrolled_at_ms);
    let catalog = project_owner_catalog(
        device_registry,
        root,
        &state,
        next_revision,
        published_at_ms,
    )?;
    let (submission_digest, raw_body) = identity.publish_envelope(
        &state.audience,
        &workspace,
        state.binding_version,
        state.enrollment_generation,
        &catalog,
    )?;

    // Persist the exact signed envelope BEFORE network transmission so lost ACKs
    // or daemon restarts can recover via `/receipt` or idempotent replay.
    state.pending_publication = Some(PendingPublication {
        catalog_revision: next_revision,
        published_at_ms,
        submission_digest,
        raw_body: raw_body.clone(),
    });
    state = write_principal_state(root, state)?;

    let client = orch_http_client(&state.audience)?;
    let publish_url = format!(
        "{}/w/{workspace}/v1/looms/{}/publish",
        state.audience, state.loom_id
    );
    let (status, body) = send_orch_json(&client, "PUT", &publish_url, raw_body)?;
    if status == 200 && body["recorded"].as_bool() == Some(true) {
        state.last_confirmed_revision = next_revision;
        state.pending_publication = None;
        write_principal_state(root, state)?;
        return Ok(json!({
            "status": "confirmed",
            "loomId": identity.loom_id,
            "workspace": workspace,
            "catalogRevision": next_revision,
            "hostCount": catalog.hosts.len(),
            "recoveredViaReceipt": false,
            "resentPublish": false,
        }));
    }
    if status == 403 || status == 409 {
        state.pending_publication = None;
        state.halted_reason = Some(format!("publish_rejected_{status}"));
        write_principal_state(root, state)?;
        return Err(err(
            status,
            if status == 403 {
                "orch_uplink_revoked_or_denied"
            } else {
                "orch_uplink_conflict"
            },
        ));
    }
    Err(err(503, "orch_uplink_ack_unconfirmed"))
}
