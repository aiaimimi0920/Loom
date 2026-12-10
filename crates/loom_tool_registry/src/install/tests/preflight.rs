use super::*;
use loom_plugin_security::{generate_signing_key, SigningKeyDocument, TrustPolicy};
use serde_json::json;

const PUBLISHER: &str = "publisher.preflight";
const PROCESS_ART: &str = r#"{
    "id":"plan-parent","name":"Parent","description":"Dependency fixture","enabled":true,
    "execution":{"type":"framework_art","framework":"process"},
    "metadata":{"dependencies":{"arts":["publisher.preflight/child"]}}
}"#;

fn trust_key(root: &Path, key: &SigningKeyDocument) {
    FrameworkRegistry::new(root)
        .trust_publisher(loom_protocol::PublisherTrustRecord {
            publisher_id: PUBLISHER.to_owned(),
            key_id: key.key_id.clone(),
            public_key: key.public_key.clone(),
            revoked: false,
        })
        .expect("install fixture publisher key");
}

fn assert_no_install_or_staging(root: &Path) {
    assert!(!root.join("arts").exists());
    assert!(!root.join("tools").exists());
    for entry in std::fs::read_dir(root).unwrap() {
        assert!(!entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".loom-art-stage-"));
    }
}

#[test]
fn dependency_plan_requires_the_pinned_key_and_does_not_install_anything() {
    let root = temp_root();
    let key = generate_signing_key("art-preflight-key");
    let dependency_zip = signed_art_zip_with_dependencies(
        "plan-parent",
        "1.2.3",
        PUBLISHER,
        b"fixture",
        &key,
        json!({
            "frameworkVersion": "^0.1",
            "arts": ["publisher.preflight/child"],
            "mcpServers": [{ "id": "publisher.preflight/lookup", "version": "=2.0.0" }]
        }),
    );
    let unsigned = plan_trusted_art_dependencies(&build_zip(PROCESS_ART, &[]), &root).unwrap_err();
    assert!(unsigned.to_string().contains("Unsigned"));
    let unknown = plan_trusted_art_dependencies(&dependency_zip, &root).unwrap_err();
    assert!(unknown.to_string().contains("Verified"));
    assert_no_install_or_staging(&root);

    trust_key(&root, &key);
    let plan = plan_trusted_art_dependencies(&dependency_zip, &root).expect("trusted Art plan");
    assert_eq!(plan.qualified_id, "publisher.preflight/plan-parent");
    assert_eq!(plan.version, semver::Version::new(1, 2, 3));
    assert_eq!(plan.dependencies.framework.as_deref(), Some("process"));
    assert_eq!(plan.dependencies.framework_version.as_deref(), Some("^0.1"));
    assert_eq!(plan.dependencies.arts, ["publisher.preflight/child"]);
    assert_eq!(plan.dependencies.mcp_servers[0].version, "=2.0.0");
    assert_no_install_or_staging(&root);

    FrameworkRegistry::new(&root)
        .revoke_publisher(PUBLISHER, &key.key_id)
        .expect("revoke fixture key");
    let revoked = plan_trusted_art_dependencies(&dependency_zip, &root).unwrap_err();
    assert!(revoked.to_string().contains("Revoked"));
    assert_no_install_or_staging(&root);
    remove_tree(&root).expect("clean Art fixture");
}

#[test]
fn official_asset_library_art_cannot_fallback_without_a_pinned_key() {
    let root = temp_root();
    let key = generate_signing_key("official-art-fixture");
    let zip = signed_art_zip("official-art", "1.0.0", "neuro.official", b"fixture", &key);
    let registry = FrameworkRegistry::new(&root);
    // Exercise an explicitly unenrolled profile irrespective of the build's release pin.
    TrustStore::default()
        .write_atomic(&registry.trust_store_path())
        .unwrap();
    let error = plan_asset_library_art_dependencies(&zip, &root).unwrap_err();
    assert!(error.to_string().contains("Verified"), "{error}");
    assert_no_install_or_staging(&root);

    registry
        .trust_publisher(loom_protocol::PublisherTrustRecord {
            publisher_id: "neuro.official".to_owned(),
            key_id: key.key_id.clone(),
            public_key: key.public_key,
            revoked: false,
        })
        .unwrap();
    let plan = plan_asset_library_art_dependencies(&zip, &root)
        .unwrap()
        .unwrap();
    assert_eq!(plan.qualified_id, "neuro.official/official-art");
    assert_no_install_or_staging(&root);
    remove_tree(&root).expect("clean Art fixture");
}

#[test]
fn signed_art_with_malformed_dependency_declarations_does_not_produce_a_plan() {
    let root = temp_root();
    let key = generate_signing_key("art-metadata-key");
    trust_key(&root, &key);
    for (dependencies, expected) in [
        (json!([]), "expected an object"),
        (json!({"arts": "child"}), "invalid Art dependencies"),
        (json!({"arts": ["child"]}), "must be publisher-qualified"),
        (
            json!({"framework": "workflow"}),
            "must match its execution framework",
        ),
        (
            json!({"runtimeBundles": ["unrecognized"]}),
            "unsupported declaration",
        ),
        (
            json!({"arts": vec!["publisher.preflight/child"; 33]}),
            "count exceeds",
        ),
        (
            json!({"mcpServers": [{"id": "publisher.preflight/mcp", "version": "bad"}]}),
            "invalid version requirement",
        ),
    ] {
        let zip = signed_art_zip_with_dependencies(
            "strict-art",
            "1.0.0",
            PUBLISHER,
            b"fixture",
            &key,
            dependencies,
        );
        let error = plan_trusted_art_dependencies(&zip, &root).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        assert_no_install_or_staging(&root);
    }
    remove_tree(&root).expect("clean Art fixture");
}

#[test]
fn invalid_or_unsigned_art_cannot_check_framework_or_fetch_children_under_strict_policy() {
    let root = temp_root();
    let framework = FrameworkRegistry::new(&root);
    let registry = ToolRegistry::new(root.join("tools"));
    let zip = build_zip(PROCESS_ART, &[]);
    let mut store = TrustStore::default();
    store.set_policy(TrustPolicy::RequireSigned);
    store.write_atomic(&root.join("plugin-trust.json")).unwrap();

    let error = install_art_from_zip(&zip, &root, &framework, &registry).unwrap_err();
    assert!(error.to_string().contains("Unsigned"));
    let error = install_art_recursive(&zip, &root, &framework, &registry, &|_| {
        panic!("unsigned Art reached the dependency fetcher")
    })
    .unwrap_err();
    assert!(error.to_string().contains("Unsigned"));
    assert_no_install_or_staging(&root);
    remove_tree(&root).expect("clean Art fixture");
}

#[test]
fn plan_rejects_art_when_the_signed_manifest_changes() {
    let root = temp_root();
    let key = generate_signing_key("art-content-key");
    trust_key(&root, &key);
    let zip = signed_art_zip("unchanged", "1.0.0", PUBLISHER, b"fixture", &key);
    let mut archive = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    let mut manifest = String::new();
    archive
        .by_name(MANIFEST_NAME)
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    let mut signature = Vec::new();
    archive
        .by_name("signature.json")
        .unwrap()
        .read_to_end(&mut signature)
        .unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    json["metadata"]["dependencies"]["arts"] = json!(["publisher.preflight/unapproved-child"]);
    let tampered_zip = build_zip(
        &json.to_string(),
        &[("bin/tool.exe", b"fixture"), ("signature.json", &signature)],
    );
    let error = plan_trusted_art_dependencies(&tampered_zip, &root).unwrap_err();
    assert!(error.to_string().contains("digest"), "{error}");
    assert_no_install_or_staging(&root);
    remove_tree(&root).expect("clean Art fixture");
}

#[test]
fn art_manifest_cannot_be_excluded_from_its_own_signature() {
    let root = temp_root();
    let mut manifest: serde_json::Value = serde_json::from_str(PROCESS_ART).unwrap();
    manifest["metadata"]["packageSecurity"] = json!({
        "signature": { "algorithm": "ed25519", "keyId": "fixture-key", "file": "manifest.json" }
    });
    let zip = build_zip(&manifest.to_string(), &[]);
    let error = plan_trusted_art_dependencies(&zip, &root).unwrap_err();
    assert!(error
        .to_string()
        .contains("Art manifest must be covered by the package signature"));
    assert_no_install_or_staging(&root);
    remove_tree(&root).expect("clean Art fixture");
}
