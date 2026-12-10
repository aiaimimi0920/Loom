fn cloud_capability_art(
    directory: &Path,
    declarations: Value,
    key: &loom_plugin_security::SigningKeyDocument,
) -> Vec<u8> {
    cloud_signed_dependency_fixture(
        directory,
        "manifest.json",
        json!({
            "id": "capability-art", "name": "Capability Art", "description": "Fixture",
            "enabled": true, "execution": {"type": "framework_art", "framework": "process"},
            "metadata": {
                "art": {"qualifiedId":"publisher.test/capability-art"},
                "dependencies": {"capabilities":declarations},
                "packageSecurity": {
                    "version":"1.0.0", "publisher":{"id":"publisher.test","keyId":key.key_id},
                    "signature":{"algorithm":"ed25519","keyId":key.key_id,"file":"signature.json"}
                }
            }
        }),
        key,
    )
}

fn cloud_capability_dependency(
    directory: &Path,
    id: &str,
    version: &str,
    key: &loom_plugin_security::SigningKeyDocument,
) -> Vec<u8> {
    cloud_signed_dependency_fixture(
        directory,
        "capability.manifest.json",
        json!({
            "schemaVersion":1, "kind":"capability", "id":id, "version":version,
            "name":"Test helper", "description":"Prerequisite install fixture",
            "publisher":{"id":"publisher.test","keyId":key.key_id},
            "hostCompatibility":{
                "loomCapabilityApi":{"minimum":"1.0"}, "hookExtensionApi":{"minimum":"1.0"}
            },
            "entrypoints":{"service":{
                "targets":{"windows-x64":{"command":"runtime/server.ps1"}},
                "processModel":"on_demand"
            }},
            "permissions":["hook.notice.show"],
            "resources":{"memoryMiB":64,"maxProcesses":1,"timeoutSeconds":10},
            "signature":{"algorithm":"ed25519","keyId":key.key_id,"file":"signature.json"}
        }),
        key,
    )
}

#[test]
fn asset_library_capability_dependency_is_locked_but_does_not_grant_or_enable() {
    use loom_tool_registry::capability::{
        CapabilityGrantStore, CapabilityInstallError, CapabilityLifecycleStatus,
        CapabilityPluginRegistry,
    };
    use loom_tool_registry::install::{
        plan_trusted_art_dependencies, verify_art_package_integrity,
    };

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let key = loom_plugin_security::generate_signing_key("art-capability");
    let package_key = loom_plugin_security::generate_signing_key("helper-capability");
    let unknown = loom_plugin_security::generate_signing_key("unknown-capability");
    let runtime = test_daemon_runtime(root, None);
    runtime
        .framework_registry
        .trust_publisher(PublisherTrustRecord {
            publisher_id: "publisher.test".into(),
            key_id: key.key_id.clone(),
            public_key: key.public_key.clone(),
            revoked: false,
        })
        .unwrap();
    runtime
        .framework_registry
        .trust_publisher(PublisherTrustRecord {
            publisher_id: "publisher.test".into(),
            key_id: package_key.key_id.clone(),
            public_key: package_key.public_key.clone(),
            revoked: false,
        })
        .unwrap();
    runtime
        .framework_registry
        .install_framework_package_from_zip(&signed_framework_package_zip("process", "1.0.0", &key))
        .unwrap();
    let id = "publisher.test/image-helper";
    let art_id = "publisher.test/capability-art";
    let art = cloud_capability_art(&root.join("art"), json!([{"id":id,"version":"^1"}]), &key);
    let plan = || plan_trusted_art_dependencies(&art, root).unwrap();
    let good =
        cloud_capability_dependency(&root.join("good"), "image-helper", "1.2.0", &package_key);
    let impostor = cloud_capability_dependency(
        &root.join("impostor"),
        "wrong-helper",
        "1.2.0",
        &package_key,
    );
    let wrong_version =
        cloud_capability_dependency(&root.join("version"), "image-helper", "1.3.0", &package_key);
    let unknown_key =
        cloud_capability_dependency(&root.join("unknown"), "image-helper", "1.2.0", &unknown);
    let registry = CapabilityPluginRegistry::new(root);
    let installer = cloud_test_art_installer(root, &runtime);
    for (bytes, expected) in [
        (impostor, 400),
        (wrong_version, 400),
        (unknown_key, 400),
        (good, 200),
    ] {
        let (status, response) = installer
            .install_from(&art, plan(), |kind, package_id, range| {
                assert_eq!(kind.as_str(), "capability");
                assert_eq!(package_id, id);
                assert_eq!(range.to_string(), "^1");
                assert!(runtime.tool_registry.get_tool(art_id).unwrap().is_none());
                assert!(registry.get(id).unwrap().is_none());
                let mut package = cloud_graph_package(bytes.clone(), "1.2.0");
                package.kind = asset_library::candidates::DependencyKind::Capability;
                Ok(package)
            })
            .unwrap();
        assert_eq!(status, expected, "{response}");
        if expected != 200 {
            assert_eq!(
                serde_json::from_str::<Value>(&response).unwrap()["error"]["dependencyKind"],
                "capability"
            );
            assert!(registry.list().unwrap().is_empty());
        }
    }

    let record = registry.get(id).unwrap().unwrap();
    assert_eq!(record.status, CapabilityLifecycleStatus::InstalledDisabled);
    assert_eq!(record.active_digest, None);
    assert!(!record.enabled_intent);
    assert!(CapabilityGrantStore::new(root).list().unwrap().is_empty());
    let digest = &record.versions[0].digest;
    assert!(matches!(
        runtime_package(&registry, id, digest),
        Err(CapabilityInstallError::PermissionRequired(_))
    ));
    let installed = runtime.tool_registry.get_tool(art_id).unwrap().unwrap();
    let lock = installed.metadata.as_ref().unwrap()["artPackage"]["lockfile"]
        .as_str()
        .unwrap();
    let recorded: Value = serde_json::from_slice(&fs::read(lock).unwrap()).unwrap();
    assert!(recorded["resolved"].as_array().unwrap().contains(&json!({
        "kind":"capability","id":id,"version":"1.2.0","sha256":digest
    })));
    verify_art_package_integrity(root, &installed, &runtime.framework_registry).unwrap();
    let (status, body) = installer
        .install_from(&art, plan(), |_, _, _| {
            panic!("must reuse the exact verified dependency")
        })
        .unwrap();
    assert_eq!(status, 200, "{body}");
    assert_eq!(registry.get(id).unwrap().unwrap(), record);

    let incompatible = cloud_capability_art(
        &root.join("incompatible"),
        json!([{"id":id,"version":"^2"}]),
        &key,
    );
    let (status, _) = installer
        .install_from(
            &incompatible,
            plan_trusted_art_dependencies(&incompatible, root).unwrap(),
            |_, _, _| panic!("must not replace installed dependencies"),
        )
        .unwrap();
    assert_eq!(status, 409);

    let trust_path = root.join("plugin-trust.json");
    let mut store = loom_plugin_security::TrustStore::load(&trust_path).unwrap();
    assert!(store.revoke("publisher.test", &package_key.key_id));
    store.write_atomic(&trust_path).unwrap();
    assert!(verify_art_package_integrity(root, &installed, &runtime.framework_registry).is_err());
}

#[test]
fn asset_library_capability_dependency_preflight_rejects_bad_declarations() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let key = loom_plugin_security::generate_signing_key("art-bad-capability");
    let runtime = test_daemon_runtime(root, None);
    runtime
        .framework_registry
        .trust_publisher(PublisherTrustRecord {
            publisher_id: "publisher.test".into(),
            key_id: key.key_id.clone(),
            public_key: key.public_key.clone(),
            revoked: false,
        })
        .unwrap();
    let valid = json!({"id":"publisher.test/fixture","version":"^1"});
    for (index, bad) in [
        json!([valid, valid]),
        json!([{"id":"fixture","version":"^1"}]),
        json!([{"id":"publisher.test/path..escape","version":"^1"}]),
        json!([{"id":"publisher.test/fixture","version":"latest"}]),
        json!([{"id":"publisher.test/fixture","version":"^1","extra":true}]),
        json!(null),
    ]
    .into_iter()
    .enumerate()
    {
        let bytes = cloud_capability_art(&root.join(format!("bad-{index}")), bad, &key);
        assert!(loom_tool_registry::install::plan_trusted_art_dependencies(&bytes, root).is_err());
    }
}
