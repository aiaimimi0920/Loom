use base64::engine::general_purpose::{STANDARD as BASE64, URL_SAFE_NO_PAD};
use base64::Engine as _;
use ed25519_dalek::{Signer as _, SigningKey};
use loom_tool_registry::credentials::{
    CredentialInput, CredentialScope, CredentialStore, CredentialValueType,
};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::path::Path;

use super::{err, UplinkResult};

#[derive(Serialize, Deserialize)]
struct StoredInstallationKey {
    secret_b64: String,
}

pub(crate) struct InstallationIdentity {
    signing: SigningKey,
    pub public_key: String,
    pub loom_id: String,
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn principal_slot_id(issuer: &str, principal: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(issuer.as_bytes());
    hasher.update([0]);
    hasher.update(principal.as_bytes());
    hex_lower(&hasher.finalize()[..16])
}

fn credential_name(issuer: &str, principal: &str) -> String {
    format!(
        "orch-uplink-ed25519-{}",
        principal_slot_id(issuer, principal)
    )
}

impl InstallationIdentity {
    pub fn from_secret_bytes(secret: [u8; 32]) -> Self {
        let signing = SigningKey::from_bytes(&secret);
        let pub_bytes = signing.verifying_key().to_bytes();
        let public_key = BASE64.encode(pub_bytes);
        let loom_id = format!("loom-{}", hex_lower(&Sha256::digest(pub_bytes)));
        Self {
            signing,
            public_key,
            loom_id,
        }
    }

    pub fn load_or_create(
        root: &Path,
        issuer: &str,
        principal: &str,
        rotate: bool,
    ) -> UplinkResult<Self> {
        let store = CredentialStore::new(root.join("orch-uplink-identity"));
        let name = credential_name(issuer, principal);
        if !rotate {
            if let Some(existing) = store
                .reveal(&name, &CredentialScope::default())
                .map_err(|_| err(500, "orch_uplink_key_store_unavailable"))?
            {
                let parsed: StoredInstallationKey = serde_json::from_str(&existing.value)
                    .map_err(|_| err(500, "orch_uplink_key_store_corrupt"))?;
                let raw = BASE64
                    .decode(parsed.secret_b64.as_bytes())
                    .map_err(|_| err(500, "orch_uplink_key_store_corrupt"))?;
                let secret: [u8; 32] = raw
                    .try_into()
                    .map_err(|_| err(500, "orch_uplink_key_store_corrupt"))?;
                return Ok(Self::from_secret_bytes(secret));
            }
        }
        let mut secret = [0u8; 32];
        OsRng.fill_bytes(&mut secret);
        let doc = StoredInstallationKey {
            secret_b64: BASE64.encode(secret),
        };
        store
            .upsert(CredentialInput {
                name,
                value: serde_json::to_string(&doc)
                    .map_err(|_| err(500, "orch_uplink_key_store_unavailable"))?,
                value_type: CredentialValueType::Json,
                scope: CredentialScope::default(),
                expires_at: None,
            })
            .map_err(|_| err(500, "orch_uplink_key_store_unavailable"))?;
        Ok(Self::from_secret_bytes(secret))
    }

    pub fn sign_json(&self, payload: &Value) -> UplinkResult<(Vec<u8>, String)> {
        let encoded =
            serde_json::to_vec(payload).map_err(|_| err(500, "orch_uplink_serialize_failed"))?;
        let signature = self.signing.sign(&encoded);
        Ok((encoded, BASE64.encode(signature.to_bytes())))
    }

    pub fn random_nonce() -> String {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        URL_SAFE_NO_PAD.encode(bytes)
    }

    pub fn bind_proof(
        &self,
        issuer: &str,
        client_id: &str,
        subject: &str,
        label: &str,
        timestamp_ms: u64,
        nonce: &str,
    ) -> UplinkResult<Value> {
        let (_, signature) = self.sign_json(&json!([
            "loom.enrollment.v1",
            "bind",
            issuer,
            client_id,
            subject,
            self.public_key,
            label,
            "register_only",
            timestamp_ms,
            nonce,
        ]))?;
        Ok(json!({
            "timestamp": timestamp_ms,
            "nonce": nonce,
            "signature": signature,
        }))
    }

    pub fn grant_proof(
        &self,
        issuer: &str,
        client_id: &str,
        subject: &str,
        audience: &str,
        timestamp_ms: u64,
        nonce: &str,
    ) -> UplinkResult<Value> {
        let (_, signature) = self.sign_json(&json!([
            "loom.enrollment.v1",
            "grant",
            issuer,
            client_id,
            subject,
            self.loom_id,
            audience,
            timestamp_ms,
            nonce,
        ]))?;
        Ok(json!({
            "timestamp": timestamp_ms,
            "nonce": nonce,
            "signature": signature,
        }))
    }

    pub fn consume_signature(
        &self,
        issuer: &str,
        audience: &str,
        ticket: &str,
    ) -> UplinkResult<String> {
        let (_, signature) = self.sign_json(&json!([
            "loom.enrollment.v1",
            "consume",
            issuer,
            audience,
            ticket,
        ]))?;
        Ok(signature)
    }

    pub fn publish_envelope<T: Serialize>(
        &self,
        audience: &str,
        workspace: &str,
        binding_version: u64,
        enrollment_generation: u64,
        catalog: &T,
    ) -> UplinkResult<(String, String)> {
        let catalog_val =
            serde_json::to_value(catalog).map_err(|_| err(500, "orch_uplink_serialize_failed"))?;
        let (signed_bytes, signature) = self.sign_json(&json!([
            "loom.catalog.publish.v1",
            audience,
            workspace,
            self.loom_id,
            binding_version,
            enrollment_generation,
            catalog_val,
        ]))?;
        let digest = URL_SAFE_NO_PAD.encode(Sha256::digest(&signed_bytes));
        let body = serde_json::to_string(&json!({
            "bindingVersion": binding_version,
            "enrollmentGeneration": enrollment_generation,
            "catalog": catalog,
            "publicKey": self.public_key,
            "signature": signature,
        }))
        .map_err(|_| err(500, "orch_uplink_serialize_failed"))?;
        Ok((digest, body))
    }

    pub fn receipt_envelope(
        &self,
        audience: &str,
        workspace: &str,
        binding_version: u64,
        enrollment_generation: u64,
        catalog_revision: u64,
        submission_digest: &str,
    ) -> UplinkResult<String> {
        let (_, signature) = self.sign_json(&json!([
            "loom.catalog.receipt.v1",
            audience,
            workspace,
            self.loom_id,
            binding_version,
            enrollment_generation,
            catalog_revision,
            submission_digest,
        ]))?;
        serde_json::to_string(&json!({
            "bindingVersion": binding_version,
            "enrollmentGeneration": enrollment_generation,
            "catalogRevision": catalog_revision,
            "submissionDigest": submission_digest,
            "publicKey": self.public_key,
            "signature": signature,
        }))
        .map_err(|_| err(500, "orch_uplink_serialize_failed"))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn uplink_connect_proof(
        &self,
        issuer: &str,
        client_id: &str,
        subject: &str,
        label: &str,
        audience: &str,
        timestamp_ms: u64,
        nonce: &str,
    ) -> UplinkResult<Value> {
        let (_, signature) = self.sign_json(&json!([
            "loom.uplink.v1",
            "connect",
            issuer,
            client_id,
            subject,
            self.public_key,
            label,
            audience,
            timestamp_ms,
            nonce,
        ]))?;
        Ok(json!({
            "timestamp": timestamp_ms,
            "nonce": nonce,
            "signature": signature,
        }))
    }

    pub fn uplink_bind_ws_signature(
        &self,
        issuer: &str,
        audience: &str,
        jti: &str,
    ) -> UplinkResult<String> {
        let (_, signature) =
            self.sign_json(&json!(
                ["loom.uplink.v1", "bind-ws", issuer, audience, jti,]
            ))?;
        Ok(signature)
    }
}
