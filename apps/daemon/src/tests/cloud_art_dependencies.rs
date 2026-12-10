fn cloud_signed_dependency_fixture(
    directory: &Path,
    manifest_file: &str,
    manifest: Value,
    key: &loom_plugin_security::SigningKeyDocument,
) -> Vec<u8> {
    fs::create_dir_all(directory.join("runtime")).unwrap();
    fs::write(
        directory.join(manifest_file),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    fs::write(
        directory.join("runtime/server.ps1"),
        b"Write-Output fixture",
    )
    .unwrap();
    loom_plugin_security::sign_package(directory, "signature.json", key).unwrap();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for path in [manifest_file, "runtime/server.ps1", "signature.json"] {
        writer
            .start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer
            .write_all(&fs::read(directory.join(path)).unwrap())
            .unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn asset_library_dependency_installs_trusted_mcp_before_art_and_respects_user_settings() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let id = "publisher.test/cloud-search";
    let key = loom_plugin_security::generate_signing_key("cloud-dependency");
    let signature = json!({"algorithm":"ed25519","keyId":key.key_id,"file":"signature.json"});
    let art = cloud_signed_dependency_fixture(
        &root.join("art-fixture"),
        "manifest.json",
        json!({
            "id":"cloud-search-art","name":"Cloud search Art","description":"MCP install test",
            "enabled":true, "execution":{"type":"framework_art","framework":"mcp"},
            "metadata":{
                "art":{"qualifiedId":"publisher.test/cloud-search-art"},
                "mcp":{"serverId":"cloud-search","packageId":id,"version":"^1","toolName":"search"},
                "dependencies":{"mcpServers":[{"id":id,"version":"^1"}]},
                "packageSecurity":{
                    "version":"1.0.0","publisher":{"id":"publisher.test","keyId":key.key_id},
                    "signature":signature
                }
            }
        }),
        &key,
    );
    let mcp = cloud_signed_dependency_fixture(
        &root.join("mcp-fixture"),
        "mcp.server.json",
        json!({
            "schemaVersion":1,"id":"cloud-search","name":"Search fixture","version":"1.2.0",
            "publisher":{"id":"publisher.test","name":"Test"},
            "transport":"stdio","entry":{"command":"runtime/server.ps1","args":[]},
            "tools":["search"],"credentials":[],"packageSecurity":{"signature":signature}
        }),
        &key,
    );
    assert!(
        loom_tool_registry::install::plan_asset_library_art_dependencies(&art, root)
            .unwrap()
            .is_none(),
        "a self-signed package cannot request automatic downloads"
    );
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
        .install_framework_package_from_zip(&signed_framework_package_zip("mcp", "1.0.0", &key))
        .unwrap();
    let plan = loom_tool_registry::install::plan_asset_library_art_dependencies(&art, root)
        .unwrap()
        .unwrap();
    let install = || {
        install_art_bytes(
            &art,
            &runtime.tool_registry,
            &runtime.framework_registry,
            &runtime.workflow_store,
            root,
            &runtime.hook_bridge,
            false,
            &BTreeSet::new(),
        )
    };
    let attempt = |advertised: &str| {
        asset_library_dependencies::install_with_mcp_from(
            root,
            &runtime.mcp_servers,
            &plan.dependencies.mcp_servers,
            |selected, requirement| {
                assert_eq!(selected, id);
                assert!(requirement.matches(&semver::Version::new(1, 2, 0)));
                Ok(asset_library::candidates::DownloadedDependency {
                    kind: asset_library::candidates::DependencyKind::Mcp,
                    version: semver::Version::parse(advertised).unwrap(),
                    bytes: mcp.clone(),
                })
            },
            install,
        )
        .unwrap()
    };
    let (status, body) = attempt("1.1.0");
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("asset_library_dependency_install_rejected"));
    assert!(runtime.mcp_servers.lock().unwrap().is_empty());
    assert!(runtime
        .tool_registry
        .get_tool("cloud-search-art")
        .unwrap()
        .is_none());
    let (status, body) = attempt("1.2.0");
    assert_eq!(status, 200, "{body}");
    assert!(runtime
        .tool_registry
        .get_tool("cloud-search-art")
        .unwrap()
        .is_some());
    let reuse = || {
        asset_library_dependencies::install_with_mcp_from(
            root,
            &runtime.mcp_servers,
            &plan.dependencies.mcp_servers,
            |_, _| panic!("existing dependency must not be downloaded or replaced"),
            install,
        )
        .unwrap()
    };
    assert_eq!(reuse().0, 200);
    let store_path = mcp_server_store_path(root);
    assert_eq!(
        set_mcp_server_enabled(
            "cloud-search",
            r#"{"enabled":false}"#,
            &runtime.mcp_servers,
            &store_path,
        )
        .unwrap()
        .0,
        200
    );
    let (status, body) = reuse();
    assert_eq!(status, 409);
    assert!(body.contains("asset_library_dependency_disabled"));
    assert!(!runtime.mcp_servers.lock().unwrap()["cloud-search"].enabled);
    assert_eq!(
        set_mcp_server_enabled(
            "cloud-search",
            r#"{"enabled":true}"#,
            &runtime.mcp_servers,
            &store_path,
        )
        .unwrap()
        .0,
        200
    );
    let installed_command = runtime.mcp_servers.lock().unwrap()["cloud-search"]
        .command
        .clone();
    fs::write(installed_command, b"tampered dependency").unwrap();
    let (status, body) = reuse();
    assert_eq!(status, 409);
    assert!(body.contains("asset_library_dependency_invalid"));
}
