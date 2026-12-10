fn cloud_graph_art(
    root: &Path,
    id: &str,
    children: &[&str],
    key: &loom_plugin_security::SigningKeyDocument,
) -> Vec<u8> {
    cloud_graph_art_with_dependencies(root, id, json!({"arts": children}), key)
}

fn cloud_graph_art_with_dependencies(
    root: &Path,
    id: &str,
    dependencies: Value,
    key: &loom_plugin_security::SigningKeyDocument,
) -> Vec<u8> {
    cloud_signed_dependency_fixture(
        &root.join(id),
        "manifest.json",
        json!({
            "id":id,"name":"Art graph fixture","description":"Art dependency regression",
            "enabled":true, "execution":{"type":"framework_art","framework":"process"},
            "metadata":{
                "art":{"qualifiedId":format!("publisher.test/{id}")},
                "dependencies":dependencies,
                "packageSecurity":{
                    "version":"1.0.0","publisher":{"id":"publisher.test","keyId":key.key_id},
                    "signature":{"algorithm":"ed25519","keyId":key.key_id,"file":"signature.json"}
                }
            }
        }),
        key,
    )
}

fn cloud_graph_package(
    bytes: Vec<u8>,
    version: &str,
) -> asset_library::candidates::DownloadedDependency {
    asset_library::candidates::DownloadedDependency {
        kind: asset_library::candidates::DependencyKind::Art,
        version: semver::Version::parse(version).unwrap(),
        bytes,
    }
}

fn cloud_test_art_installer<'a>(
    root: &'a Path,
    runtime: &'a DaemonRuntime,
) -> asset_library_art_graph::Installer<'a> {
    asset_library_art_graph::Installer {
        root,
        servers: &runtime.mcp_servers,
        tools: &runtime.tool_registry,
        frameworks: &runtime.framework_registry,
        workflows: &runtime.workflow_store,
        bridge: &runtime.hook_bridge,
    }
}

#[test]
fn asset_library_dependency_graph_locks_children_before_parent_and_reuses_them() {
    use loom_tool_registry::install::{
        plan_trusted_art_dependencies, verify_trusted_art_dependency,
    };
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let key = loom_plugin_security::generate_signing_key("art-graph");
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
        .install_framework_package_from_zip(&signed_framework_package_zip("process", "1.0.0", &key))
        .unwrap();
    let leaf_id = "publisher.test/graph-leaf";
    let middle_id = "publisher.test/graph-middle";
    let root_id = "publisher.test/graph-root";
    let leaf = cloud_graph_art(root, "graph-leaf", &[], &key);
    let middle = cloud_graph_art(root, "graph-middle", &[leaf_id], &key);
    let parent = cloud_graph_art(root, "graph-root", &[middle_id, leaf_id], &key);
    let plan = || plan_trusted_art_dependencies(&parent, root).unwrap();
    let installer = cloud_test_art_installer(root, &runtime);

    let mut lookups = Vec::new();
    let (status, body) = installer
        .install_from(&parent, plan(), |kind, id, range| {
            assert!(matches!(
                kind,
                asset_library::candidates::DependencyKind::Art
            ));
            assert_eq!(*range, semver::VersionReq::STAR);
            assert!(runtime.tool_registry.get_tool(root_id).unwrap().is_none());
            lookups.push(id.to_owned());
            let bytes = match id {
                id if id == middle_id => &middle,
                id if id == leaf_id => &leaf,
                _ => panic!("unexpected dependency {id}"),
            };
            Ok(cloud_graph_package(bytes.clone(), "1.0.0"))
        })
        .unwrap();
    assert_eq!(status, 200, "{body}");
    assert_eq!(lookups, [middle_id, leaf_id]);
    let installed = runtime.tool_registry.get_tool(root_id).unwrap().unwrap();
    verify_trusted_art_dependency(root, &installed, &runtime.framework_registry).unwrap();
    let lock = installed.metadata.as_ref().unwrap()["artPackage"]["lockfile"]
        .as_str()
        .unwrap();
    let recorded: Value = serde_json::from_slice(&fs::read(lock).unwrap()).unwrap();
    assert!(recorded["resolved"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| {
            entry["kind"] == "art" && entry["id"] == middle_id && entry["version"] == "1.0.0"
        }));
    let (status, body) = installer
        .install_from(&parent, plan(), |_, _, _| {
            panic!("verified installed children must not be downloaded again")
        })
        .unwrap();
    assert_eq!(status, 200, "{body}");
    let update = cloud_graph_art(&root.join("updates"), "graph-leaf", &[root_id], &key);
    let leaf_before = runtime
        .tool_registry
        .get_tool(leaf_id)
        .unwrap()
        .unwrap()
        .metadata;
    let (status, body) = installer
        .install_from(
            &update,
            plan_trusted_art_dependencies(&update, root).unwrap(),
            |_, _, _| panic!("the cycle uses only already installed packages"),
        )
        .unwrap();
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("dependency cycle"));
    assert_eq!(
        runtime
            .tool_registry
            .get_tool(leaf_id)
            .unwrap()
            .unwrap()
            .metadata,
        leaf_before
    );
}

#[test]
fn asset_library_dependency_graph_rejects_mismatched_unknown_and_cyclic_children() {
    use loom_tool_registry::install::plan_trusted_art_dependencies;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let key = loom_plugin_security::generate_signing_key("graph-trusted");
    let unknown = loom_plugin_security::generate_signing_key("graph-unknown");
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
    let child_id = "publisher.test/graph-child";
    let top_id = "publisher.test/graph-top";
    let next_id = "publisher.test/no-fetch";
    let top = cloud_graph_art(root, "graph-top", &[child_id], &key);
    let cycle = cloud_graph_art(root, "graph-child", &[top_id, next_id], &key);
    let fake = cloud_graph_art(root, "graph-impostor", &[next_id], &key);
    let unsigned_by_local_key = cloud_graph_art(
        &root.join("unknown-fixture"),
        "graph-child",
        &[next_id],
        &unknown,
    );
    let plan = || plan_trusted_art_dependencies(&top, root).unwrap();
    let installer = cloud_test_art_installer(root, &runtime);
    for (bytes, version, status_code, error_code) in [
        (
            &cycle,
            "1.0.1",
            400,
            "asset_library_dependency_package_rejected",
        ),
        (
            &fake,
            "1.0.0",
            400,
            "asset_library_dependency_package_rejected",
        ),
        (
            &unsigned_by_local_key,
            "1.0.0",
            400,
            "asset_library_dependency_package_rejected",
        ),
        (&cycle, "1.0.0", 409, "asset_library_dependency_cycle"),
    ] {
        let mut calls = 0;
        let (status, body) = installer
            .install_from(&top, plan(), |_, id, _| {
                assert_eq!(id, child_id);
                calls += 1;
                Ok(cloud_graph_package(bytes.clone(), version))
            })
            .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(status, status_code, "{body}");
        assert!(body.contains(error_code));
        assert!(runtime.tool_registry.list_tools().unwrap().is_empty());
    }
}

#[test]
fn asset_library_dependency_graph_caps_depth_and_work_before_additional_downloads() {
    use loom_tool_registry::install::plan_trusted_art_dependencies;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let key = loom_plugin_security::generate_signing_key("graph-budget");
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
    let installer = cloud_test_art_installer(root, &runtime);
    let top = cloud_graph_art(root, "depth-0", &["publisher.test/depth-1"], &key);
    let mut lookups = 0;
    let (status, body) = installer
        .install_from(
            &top,
            plan_trusted_art_dependencies(&top, root).unwrap(),
            |_, id, _| {
                lookups += 1;
                assert_eq!(id, format!("publisher.test/depth-{lookups}"));
                let bytes = cloud_graph_art(
                    root,
                    &format!("depth-{lookups}"),
                    &[&format!("publisher.test/depth-{}", lookups + 1)],
                    &key,
                );
                Ok(cloud_graph_package(bytes, "1.0.0"))
            },
        )
        .unwrap();
    assert_eq!(lookups, 7);
    assert_eq!(status, 409);
    assert!(body.contains("asset_library_dependency_depth"));
    assert!(runtime.tool_registry.list_tools().unwrap().is_empty());

    let wide_ids: Vec<_> = (0..32)
        .map(|i| format!("publisher.test/wide-{i}"))
        .collect();
    let wide_refs: Vec<_> = wide_ids.iter().map(String::as_str).collect();
    let wide = cloud_graph_art(root, "wide-top", &wide_refs, &key);
    let first = cloud_graph_art(root, "wide-0", &["publisher.test/overflow"], &key);
    lookups = 0;
    let (status, body) = installer
        .install_from(
            &wide,
            plan_trusted_art_dependencies(&wide, root).unwrap(),
            |_, id, _| {
                lookups += 1;
                assert_eq!(id, "publisher.test/wide-0");
                Ok(cloud_graph_package(first.clone(), "1.0.0"))
            },
        )
        .unwrap();
    assert_eq!(lookups, 1);
    assert_eq!(status, 409);
    assert!(body.contains("asset_library_dependency_budget"));
    assert!(runtime.tool_registry.list_tools().unwrap().is_empty());
}
