#[test]
#[ignore = "requires a loopback AssetLibrary fixture serving real, test-signed official Art archives"]
fn asset_library_official_art_candidate_trial() {
    use asset_library::candidates::load_trial_dependency;
    use loom_tool_registry::install::{
        plan_asset_library_art_dependencies, verify_installed_trusted_mcp_dependency,
        verify_trusted_art_dependency,
    };
    use std::cell::RefCell;

    let config: Value = serde_json::from_str(
        &std::env::var("LOOM_OFFICIAL_ART_TRIAL").expect("explicit loopback trial"),
    )
    .unwrap();
    let _env_guard = lock_ignoring_poison(&ENV_LOCK);
    let root = tempfile::tempdir().unwrap();
    struct ControlRootGuard(Option<std::ffi::OsString>);
    impl Drop for ControlRootGuard {
        fn drop(&mut self) {
            if let Some(value) = &self.0 {
                std::env::set_var("LOOM_CONTROL_PLANE_ROOT", value);
            } else {
                std::env::remove_var("LOOM_CONTROL_PLANE_ROOT");
            }
        }
    }
    let _control_root_guard = ControlRootGuard(std::env::var_os("LOOM_CONTROL_PLANE_ROOT"));
    std::env::set_var("LOOM_CONTROL_PLANE_ROOT", root.path());
    let runtime = test_daemon_runtime(root.path(), None);
    let trial = asset_library::OfficialArtTrial::new(config.clone(), root.path());
    let selections = config["selections"].as_array().unwrap();
    let expected = [
        ("custom-image-search", "mcp", Some("neuro-image-search")),
        ("custom-stock-monitor", "mcp", Some("stock-api")),
        ("custom-1770146354922", "process", None),
        ("custom-1770131241684", "process", None),
        ("custom-remove-bg-cloud", "cloud_api", None),
        ("image-ab-compare", "process", None),
    ];
    assert_eq!(selections.len(), expected.len());
    assert!(runtime
        .tool_registry
        .get_tool("neuro.official/image-ab-compare")
        .unwrap()
        .is_none());
    assert!(runtime.mcp_servers.lock().unwrap().is_empty());
    for (_, id, _) in expected {
        assert!(!runtime.framework_registry.is_installed(id));
    }

    let mut wrong_selection = selections[0].clone();
    wrong_selection["sha256"] = json!("0".repeat(64));
    assert_eq!(
        trial.package(wrong_selection).err().unwrap().code,
        "asset_library_install_selection_changed"
    );
    let sample = trial.package(selections[0].clone()).ok().unwrap();
    assert!(plan_asset_library_art_dependencies(&sample.bytes, root.path()).is_err());
    let key_id = config["testPublicKey"]["keyId"].as_str().unwrap();
    assert!(key_id.starts_with("trial-only-"));
    runtime
        .framework_registry
        .trust_publisher(PublisherTrustRecord {
            publisher_id: "neuro.official".into(),
            key_id: key_id.into(),
            public_key: config["testPublicKey"]["publicKey"]
                .as_str()
                .unwrap()
                .into(),
            revoked: false,
        })
        .unwrap();

    let installer = cloud_test_art_installer(root.path(), &runtime);
    let mut fetched_frameworks = BTreeSet::new();
    for (selection, (id, framework, dependency)) in selections.iter().zip(expected) {
        let qualified = format!("neuro.official/{id}");
        assert_eq!(selection["qualifiedId"], qualified);
        let package = trial
            .package(selection.clone())
            .unwrap_or_else(|e| panic!("download {qualified}: HTTP {} {}", e.status, e.code));
        assert_eq!(sha256_bytes(&package.bytes), selection["sha256"]);
        let plan = || {
            plan_asset_library_art_dependencies(&package.bytes, root.path())
                .unwrap()
                .expect("trusted Art plan")
        };
        assert_eq!(plan().qualified_id, qualified);
        assert_eq!(plan().version.to_string(), selection["version"]);
        let first_framework = fetched_frameworks.insert(framework);
        let requests = RefCell::new(Vec::new());
        let (status, body) = installer
            .install_from_sources(
                &package.bytes,
                plan(),
                |kind, package_id, range| {
                    assert_eq!(kind.as_str(), "mcp");
                    assert_eq!(
                        package_id,
                        format!("neuro.official/{}", dependency.unwrap())
                    );
                    assert!(runtime.framework_registry.is_installed(framework));
                    assert!(runtime
                        .tool_registry
                        .get_tool(&qualified)
                        .unwrap()
                        .is_none());
                    requests.borrow_mut().push(package_id.to_owned());
                    load_trial_dependency(&trial, kind, package_id, range)
                },
                |name| {
                    assert_eq!(name, framework);
                    assert!(runtime
                        .tool_registry
                        .get_tool(&qualified)
                        .unwrap()
                        .is_none());
                    requests.borrow_mut().push(name.to_owned());
                    trial.framework(name)
                },
            )
            .unwrap();
        assert_eq!(status, 200, "{qualified}: {body}");
        let mut wanted = Vec::new();
        if first_framework {
            wanted.push(framework.to_owned());
        }
        if let Some(dependency) = dependency {
            wanted.push(format!("neuro.official/{dependency}"));
            let servers = runtime.mcp_servers.lock().unwrap();
            let server = &servers[dependency];
            assert!(server.credential_bindings.is_empty());
            verify_installed_trusted_mcp_dependency(root.path(), server).unwrap();
        }
        assert_eq!(requests.into_inner(), wanted);
        let installed = runtime.tool_registry.get_tool(&qualified).unwrap().unwrap();
        verify_trusted_art_dependency(root.path(), &installed, &runtime.framework_registry)
            .unwrap();
        assert_eq!(
            installer
                .install_from_sources(
                    &package.bytes,
                    plan(),
                    |_, _, _| panic!("already installed MCP must not download again"),
                    |_| panic!("already installed framework must not download again"),
                )
                .unwrap()
                .0,
            200
        );
        println!("OFFICIAL_ART_INSTALLED {qualified} {}", selection["sha256"]);
    }
    execute_official_trial_images(&runtime);
    official_runtime_readback::verify_local(&trial, &config).expect("verify five runtime archives");
}

fn execute_official_trial_images(runtime: &DaemonRuntime) {
    use base64::Engine as _;
    use image::ImageEncoder as _;

    let encode_png = |pixels: &[u8]| {
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                pixels,
                (pixels.len() / 4) as u32,
                1,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    };
    let primary = encode_png(&[22, 126, 200, 190]);
    let comparison = encode_png(&[220, 100, 30, 255, 40, 120, 35, 100]);
    let output_data = |result: &Value| {
        [
            "/output_base64",
            "/output/output_base64",
            "/content/0/data",
            "/output/content/0/data",
        ]
        .iter()
        .find_map(|path| result.pointer(path).and_then(Value::as_str))
        .expect("actual image output")
        .to_owned()
    };
    for (id, inputs, params) in [
        (
            "custom-1770146354922",
            json!({"input":primary}),
            json!({"quality_num":90, "lossless":true}),
        ),
        (
            "custom-1770131241684",
            json!({"input":comparison, "reference":primary}),
            json!({"strength":80}),
        ),
        (
            "image-ab-compare",
            json!({"input":primary, "reference":comparison}),
            json!({}),
        ),
    ] {
        let response = expect_json_text_route_response(
            route_request(
                runtime,
                &parsed_request(
                    "POST",
                    &format!("/v1/tools/{id}/execute"),
                    &[],
                    Some(&json!({"arguments":{"inputs":inputs,"params":params}}).to_string()),
                ),
            ),
            200,
        );
        assert_eq!(response["status"], "succeeded", "{id}: {response}");
        let result = &response["result"];
        let output = output_data(result);
        let bytes = loom_image_io::decode_data_url_bytes(&output).unwrap();
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap();
        match id {
            "custom-1770146354922" => {
                let source = loom_image_io::decode_data_url_bytes(&primary).unwrap();
                let original =
                    image::load_from_memory_with_format(&source, image::ImageFormat::Png).unwrap();
                assert!(bytes.len() <= source.len());
                assert_eq!(image.to_rgba8(), original.to_rgba8());
            }
            "custom-1770131241684" => {
                assert_eq!(result["algorithm"], "oklab-statistical-transfer");
                assert_eq!((image.width(), image.height()), (2, 1));
            }
            "image-ab-compare" => {
                assert_eq!(output, primary);
                assert_eq!(result["comparison_image"]["content"][0]["data"], comparison);
            }
            _ => unreachable!(),
        }
        println!("OFFICIAL_ART_EXECUTED neuro.official/{id}");
    }
}
