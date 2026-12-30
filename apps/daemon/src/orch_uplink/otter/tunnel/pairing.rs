use super::{
    client, err, node_id, now_ms, Digest, InstallationIdentity, Owner, Path, Sha256, Stop,
    UplinkError, UplinkResult, Value,
};
use loom_tool_registry::credentials::{
    CredentialInput, CredentialScope, CredentialStore, CredentialValueType,
};
use serde_json::json;
use std::path::PathBuf;

fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn valid_token(token: &str) -> bool {
    token.strip_prefix("orch_node_").is_some_and(|s| hex(s, 48))
}

fn invalid() -> UplinkError {
    err(502, "orch_otter_pair_invalid")
}
fn store_failed() -> UplinkError {
    err(500, "orch_otter_credential_invalid")
}

pub(super) struct Pairing {
    pub(super) node: String,
    pub(super) ws: String,
    root: PathBuf,
    pub(super) origin: String,
    workspace: String,
    pub(super) hub: String,
    issuer: String,
    principal: String,
    loom: String,
    public_key: String,
    binding: u64,
    generation: u64,
    host: String,
    compute_epoch: String,
    slot: String,
}

impl Pairing {
    pub(super) fn new(root: &Path, owner: &Owner, host: &str) -> UplinkResult<Self> {
        let denied = || err(403, "orch_otter_device_denied");
        let grant = owner.otter_compute.get(host).ok_or_else(denied)?;
        let workspace = owner
            .workspace
            .as_deref()
            .filter(|s| hex(s, 64))
            .ok_or_else(denied)?;
        let origin = client::validate_audience(&owner.audience)?;
        let hub = format!("{origin}/w/{workspace}");
        let ws = format!("{}/v1/nodes/ws", hub.replacen("http", "ws", 1));
        if !owner.can_execute
            || owner.halted_reason.is_some()
            || !owner.shared_device_ids.contains(host)
            || !hex(&grant.grant_id, 32)
            || host.is_empty()
            || host.len() > 128
            || host.trim() != host
            || host.chars().any(char::is_control)
            || host == crate::LOCAL_REGISTRY_HOST
            || owner.binding_version == 0
            || owner.enrollment_generation == 0
            || owner.audience != origin
            || owner.ws_url.as_deref() != Some(ws.as_str())
            || !owner
                .loom_id
                .strip_prefix("loom-")
                .is_some_and(|s| hex(s, 64))
        {
            return Err(denied());
        }
        let node = node_id(owner, host);
        // The node incorporates the host, installation, Hub generations and grant.
        // A newly trusted registry key must not inherit the previous device's slot.
        let scope = json!([
            owner.issuer,
            owner.principal,
            hub,
            node,
            grant.epoch,
            grant.key
        ]);
        let slot = format!("otter-{:x}", Sha256::digest(scope.to_string()));
        Ok(Self {
            root: root.into(),
            node,
            ws,
            origin,
            workspace: workspace.into(),
            hub,
            slot,
            issuer: owner.issuer.clone(),
            principal: owner.principal.clone(),
            loom: owner.loom_id.clone(),
            public_key: owner.public_key.clone(),
            binding: owner.binding_version,
            generation: owner.enrollment_generation,
            host: host.into(),
            compute_epoch: grant.compute_epoch(),
        })
    }

    pub(super) fn token(&self, profile: &Value, stop: &Stop) -> UplinkResult<String> {
        stop.check()?;
        let id =
            InstallationIdentity::load_or_create(&self.root, &self.issuer, &self.principal, false)?;
        if id.loom_id != self.loom || id.public_key != self.public_key {
            return Err(err(409, "orch_identity_changed"));
        }
        let store = CredentialStore::new(self.root.join("orch-otter-credentials"));
        let scope = CredentialScope::default();
        if let Some(saved) = store
            .reveal(&self.slot, &scope)
            .map_err(|_| store_failed())?
        {
            let doc: Value = serde_json::from_str(&saved.value).map_err(|_| store_failed())?;
            if saved.value_type != CredentialValueType::Json
                || saved.expires_at.is_some()
                || saved.scope != scope
                || doc["slot"] != self.slot
            {
                return Err(store_failed());
            }
            return doc["token"]
                .as_str()
                .filter(|s| valid_token(s))
                .map(str::to_owned)
                .ok_or_else(store_failed);
        }
        let token = self.pair(id, profile, stop)?;
        // Completion consumes the one-time code. Persist even if the LAN peer
        // disconnected during that POST; the pump checks cancellation before I/O.
        store
            .upsert(CredentialInput {
                name: self.slot.clone(),
                value: json!({"slot":self.slot,"token":token}).to_string(),
                value_type: CredentialValueType::Json,
                scope,
                expires_at: None,
            })
            .map_err(|_| store_failed())?;
        Ok(token)
    }

    fn pair(&self, id: InstallationIdentity, profile: &Value, stop: &Stop) -> UplinkResult<String> {
        stop.check()?;
        let http = client::orch_http_client(&self.origin)?;
        let timestamp = now_ms();
        let nonce = InstallationIdentity::random_nonce();
        let (_, signature) = id.sign_json(&json!([
            "loom.otter-pair.v1",
            self.origin,
            self.workspace,
            self.loom,
            self.binding,
            self.generation,
            self.host,
            self.compute_epoch,
            timestamp,
            nonce
        ]))?;
        let body = json!({"bindingVersion":self.binding, "enrollmentGeneration":self.generation,
            "publicKey":self.public_key, "hostId":self.host, "computeEpoch":self.compute_epoch,
            "timestamp":timestamp, "nonce":nonce, "signature":signature});
        let url = format!("{}/v1/looms/{}/otter-pair", self.hub, self.loom);
        stop.check()?;
        let (status, receipt) = client::send_orch_json(&http, "POST", &url, body.to_string())?;
        if status != 200 {
            return Err(err(
                502,
                match status {
                    403 => "orch_pair_forbidden",
                    409 => "orch_pair_conflict",
                    _ => "orch_pair_unavailable",
                },
            ));
        }
        if receipt["nodeId"] != self.node
            || !receipt["expiresAt"]
                .as_u64()
                .is_some_and(|t| t > now_ms() && t <= timestamp.saturating_add(150_000))
        {
            return Err(invalid());
        }
        let code = receipt["pairingCode"]
            .as_str()
            .filter(|s| s.strip_prefix("orch_loom_").is_some_and(|s| hex(s, 48)))
            .ok_or_else(invalid)?;
        let complete = json!({"pairing_code":code,"profile":profile}).to_string();
        stop.check()?;
        let url = format!("{}/v1/pairing/complete", self.hub);
        let (status, receipt) = client::send_orch_json(&http, "POST", &url, complete)?;
        if status != 200 || receipt["node_id"] != self.node {
            return Err(invalid());
        }
        receipt["node_token"]
            .as_str()
            .filter(|s| valid_token(s))
            .map(str::to_owned)
            .ok_or_else(invalid)
    }
}
