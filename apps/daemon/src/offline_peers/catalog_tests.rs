use super::*;

fn fixture() -> (Peer, SigningKeyDocument, CatalogProof) {
    let key = generate_signing_key("peer");
    let id = trust::peer_id(&key.public_key).unwrap_or_else(|_| panic!("fixture key"));
    let peer = Peer {
        peer_id: id.clone(),
        public_key: key.public_key.clone(),
        certificate: None,
        name: "B".to_owned(),
        origin: "https://b.example.test".to_owned(),
        enabled: true,
    };
    let challenge = Challenge {
        source_id: format!("loom-{}", "a".repeat(64)),
        target_id: id,
        nonce: "a".repeat(32),
        timestamp_ms: unix_time_millis(),
        signature: "A".repeat(88),
    };
    let expires_at_ms = challenge.timestamp_ms + CATALOG_TTL_MS;
    let mut proof = CatalogProof {
        challenge,
        expires_at_ms,
        transfer_protocol: "loom.offline-transfer.v1".to_owned(),
        signature: String::new(),
        devices: vec![CatalogDevice {
            device_id: "otter-b".to_owned(),
            name: "Receiver".to_owned(),
            policy: "auto".to_owned(),
        }],
        users: vec![],
    };
    sign(&key, &mut proof);
    (peer, key, proof)
}

fn sign(key: &SigningKeyDocument, proof: &mut CatalogProof) {
    proof.signature =
        sign_message(key, &proof.message().unwrap_or_else(|_| panic!("message"))).unwrap();
}

#[test]
fn offline_catalog_signature_binds_device_metadata_and_purpose() {
    let (peer, key, mut proof) = fixture();
    assert!(proof.verify(&peer, &proof.challenge).is_ok());
    let original = std::mem::replace(&mut proof.devices[0].name, "Forged name".to_owned());
    assert!(proof.verify(&peer, &proof.challenge).is_err());
    proof.devices[0].name = original;
    assert!(proof.verify(&peer, &proof.challenge).is_ok());

    let valid_prefix = proof.challenge.message("catalog-response");
    let valid_message = proof
        .message()
        .unwrap_or_else(|_| panic!("catalog message"));
    let payload_digest = valid_message
        .strip_prefix(valid_prefix.as_slice())
        .expect("catalog-specific signature domain");
    let mut wrong_purpose = proof.challenge.message("response");
    wrong_purpose.extend_from_slice(payload_digest);
    proof.signature = sign_message(&key, &wrong_purpose).unwrap();
    assert!(proof.verify(&peer, &proof.challenge).is_err());
}

#[test]
fn offline_catalog_signature_binds_login_identity_without_credentials() {
    let (peer, key, mut proof) = fixture();
    proof.users.push(crate::connected_users::User {
        issuer: "https://accounts.example".into(),
        account_id: "user-1".into(),
        name: "Alice".into(),
    });
    sign(&key, &mut proof);
    assert!(proof.verify(&peer, &proof.challenge).is_ok());
    proof.users[0].name = "Mallory".into();
    assert!(proof.verify(&peer, &proof.challenge).is_err());
    proof.users.push(proof.users[0].clone());
    sign(&key, &mut proof);
    assert!(proof.verify(&peer, &proof.challenge).is_err());
}

#[test]
fn offline_catalog_rejects_expired_duplicate_and_over_budget_signed_payloads() {
    let (peer, key, mut proof) = fixture();
    proof.devices.push(proof.devices[0].clone());
    sign(&key, &mut proof);
    assert!(proof.verify(&peer, &proof.challenge).is_err());
    proof.devices = (0..65)
        .map(|i| CatalogDevice {
            device_id: format!("otter-{i}"),
            name: "Otter".to_owned(),
            policy: "confirm".to_owned(),
        })
        .collect();
    sign(&key, &mut proof);
    assert!(proof.verify(&peer, &proof.challenge).is_err());
    proof.devices.clear();
    proof.challenge.timestamp_ms -= 6_000;
    proof.expires_at_ms = proof.challenge.timestamp_ms + CATALOG_TTL_MS;
    sign(&key, &mut proof);
    assert!(proof.verify(&peer, &proof.challenge).is_err());
}
