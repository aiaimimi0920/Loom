#[test]
fn legacy_workflow_art_http_uninstall_keeps_the_source_workflow() {
    const ID: &str = "hook-wf-hook-pipeline-9d0e59f2";
    const WORKFLOW: &str = "hook-pipeline-9d0e59f2";
    let root = unique_temp_dir("legacy-art-uninstall");
    let daemon =
        LoomDaemon::bind(DaemonConfig::localhost(0).with_control_plane_root(&root)).unwrap();
    let source = "name: Legacy Art source\nnodes:\n  - id: original\n    uses: __sticker__\n";
    daemon
        .runtime
        .workflow_store
        .save_workflow(WORKFLOW, source)
        .unwrap();
    let flat = root.join("arts").join(ID);
    let version = flat.join("versions/0.1.4-23bd61f75d1c");
    fs::create_dir_all(&version).unwrap();
    let mut manifest = json!({
        "id": ID, "name": "颜色迁移-压缩", "description": "Local workflow Art", "enabled": true,
        "execution": {"type": "workflow", "workflowId": WORKFLOW},
        "metadata": {
            "art": {"englishName": "color-transfer-compress"},
            "authoring": {"origin": "local", "frameworkId": "neuro.official/workflow"},
            "packageSecurity": {"version": "0.1.4"}
        }
    });
    fs::write(version.join("manifest.json"), manifest.to_string()).unwrap();
    fs::write(flat.join("active.json"), json!({
        "active": {"path": "versions/0.1.4-23bd61f75d1c", "version": "0.1.4", "digest": "23bd61f75d1c", "lockfile": "unused"},
        "previous": null, "localAuthoring": true, "bundledCatalog": false
    }).to_string()).unwrap();
    manifest["metadata"]["artPackage"] =
        json!({"qualifiedId": ID, "version": "0.1.4", "dir": version});
    let registry = daemon.runtime.tool_registry.clone();
    registry
        .save_tool(serde_json::from_value(manifest).unwrap())
        .unwrap();
    let workflows = daemon.runtime.workflow_store.clone();
    let before = workflows.load_workflow(WORKFLOW).unwrap();
    let port = daemon.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    let mut server = ConcurrencyTestFixture::new(tx, thread::spawn(move || daemon.serve_until(rx)));
    let (status, response) = admin(
        port,
        "POST",
        &format!("/v1/arts/{ID}/uninstall"),
        Some(json!({})),
    );

    assert_eq!(status, 200, "{response}");
    assert_eq!(response["uninstalled"], true);
    assert!(registry.get_tool(ID).unwrap().is_none());
    assert!(!flat.exists());
    assert_eq!(workflows.load_workflow(WORKFLOW).unwrap(), before);
    server.finish().unwrap();
    remove_test_dir(&root);
}
