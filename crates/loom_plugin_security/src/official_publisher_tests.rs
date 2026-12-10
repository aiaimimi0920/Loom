use std::fs;

use loom_protocol::{PackageSignature, PackageTrustStatus, PublisherIdentity};
use serde_json::json;

use super::*;
use crate::{
    generate_signing_key, sign_package, tests::temp_dir, verify_package_signature, TrustStore,
};

#[test]
fn release_pin_is_a_public_key_only_document() {
    // Checks the actual build input, including a non-null release pin once enrolled.
    parse_pin(RELEASE_DOCUMENT).expect("well-formed embedded publisher pin");
    let public = generate_signing_key("official-release").public_key;
    for rejected in [
        json!({"keyId":"","publicKey":public}),
        json!({"keyId":"not a key-id","publicKey":public}),
        json!({"keyId":"official-release","publicKey":"not a key"}),
        json!({"keyId":"official-release","publicKey":"AQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}),
        json!({"keyId":"official-release","publicKey":public,"privateKey":"unexpected"}),
        json!({"keyId":"official-release","publicKey":public,"publisherId":"other.publisher"}),
    ] {
        assert!(parse_pin(&rejected.to_string()).is_err(), "{rejected}");
    }
}

#[test]
fn fresh_profile_verifies_only_the_release_pinned_key_without_persisting_or_granting() {
    let profile = temp_dir("release-pin");
    let package = profile.join("package");
    fs::create_dir(&package).unwrap();
    fs::write(package.join("manifest.json"), b"{}\n").unwrap();
    let trust_path = profile.join("plugin-trust.json");
    let approved = generate_signing_key("official-release");
    let document = json!({"keyId":approved.key_id,"publicKey":approved.public_key}).to_string();
    let publisher = PublisherIdentity {
        id: PUBLISHER_ID.into(),
        key_id: Some(approved.key_id.clone()),
        ..Default::default()
    };
    let signature = PackageSignature {
        algorithm: "ed25519".into(),
        key_id: approved.key_id.clone(),
        file: "signature.json".into(),
    };
    sign_package(&package, &signature.file, &approved).unwrap();
    let no_pin = TrustStore::load_with_release_pin(&trust_path, || Ok(None)).unwrap();
    assert_eq!(
        verify_package_signature(&package, Some(&publisher), Some(&signature), &no_pin).unwrap(),
        PackageTrustStatus::Verified
    );
    let load = || TrustStore::load_with_release_pin(&trust_path, || parse_pin(&document));
    let mut store = load().unwrap();
    assert_eq!(
        verify_package_signature(&package, Some(&publisher), Some(&signature), &store).unwrap(),
        PackageTrustStatus::Trusted
    );
    assert!(!trust_path.exists(), "loading must not mutate local policy");
    assert!(store.trusted_publishers.is_empty());

    let different_key = generate_signing_key(&approved.key_id);
    sign_package(&package, &signature.file, &different_key).unwrap();
    assert!(
        verify_package_signature(&package, Some(&publisher), Some(&signature), &store).is_err()
    );
    sign_package(&package, &signature.file, &approved).unwrap();

    // Local revocation survives reload and is not reset when a release supplies the same pin.
    assert!(store.revoke(PUBLISHER_ID, &approved.key_id));
    store.write_atomic(&trust_path).unwrap();
    let loaded = load().unwrap();
    assert_eq!(
        verify_package_signature(&package, Some(&publisher), Some(&signature), &loaded).unwrap(),
        PackageTrustStatus::Revoked
    );
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn existing_profiles_keep_explicit_policy_and_untrust_instead_of_reseeding() {
    let root = temp_dir("release-pin-local-policy");
    let path = root.join("plugin-trust.json");
    let key = generate_signing_key("official-release");
    let document = json!({"keyId":key.key_id,"publicKey":key.public_key}).to_string();
    let load = || TrustStore::load_with_release_pin(&path, || parse_pin(&document));
    let mut store = load().unwrap();
    assert!(store.untrust_publisher_id(PUBLISHER_ID));
    store.set_policy(crate::TrustPolicy::RequireTrusted);
    store.write_atomic(&path).unwrap();
    let loaded = load().unwrap();
    assert_eq!(loaded, store);
    assert!(loaded.publishers.is_empty());
    fs::write(&path, b"not-json").unwrap();
    assert!(load().is_err());
    fs::remove_dir_all(root).unwrap();
}
