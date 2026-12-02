// Shared DaemonRuntime builders, Otter bridge route helpers, and cached fixture rustc compiler.
fn test_daemon_runtime_from_config(
    control_plane_root: &Path,
    mut config: DaemonConfig,
) -> DaemonRuntime {
    let config_root = config
        .configuration_root
        .take()
        .unwrap_or_else(|| control_plane_root.join("config"));
    let run_store: Box<dyn RunEvidenceStore> = match config.run_store {
        RunStoreConfig::Memory => Box::new(InMemoryRunEvidenceStore::default()),
        RunStoreConfig::Sqlite(path) => {
            Box::new(SqliteRunEvidenceStore::open(path).expect("open test sqlite run store"))
        }
    };
    let run_store_status = run_store.status();
    let ai_gateway = build_ai_gateway(config.ai_gateway, Some(control_plane_root))
        .expect("build test AI Gateway");
    let settings_base_url = std::env::var("LOOM_SETTINGS_BASE_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:0/settings".to_owned());
    let mcp_servers = Arc::new(Mutex::new(load_persisted_mcp_servers(control_plane_root)));
    let tool_registry = ToolRegistry::new(control_plane_root.join("tools"));
    let workflow_store = WorkflowStore::new(control_plane_root.join("workflows"));
    let hook_bridge = Arc::new(Mutex::new(OtterBridgeRuntime::new(
        control_plane_root.join("workflows"),
    )));
    hook_bridge.lock().unwrap().discovery = Some(
        write_local_capability_manifest(
            &control_plane_root.join("capabilities"),
            "127.0.0.1:1".parse().unwrap(),
            None,
        )
        .expect("publish isolated test discovery"),
    );
    let surface_instances = Arc::new(Mutex::new(
        SurfaceInstanceStore::new(
            control_plane_root
                .join("surface-instances")
                .join("instances.json"),
        )
        .expect("open test Surface instance store"),
    ));
    let surface_resources = Arc::new(Mutex::new(
        SurfaceResourceStore::new(control_plane_root.join("surface-resources"))
            .expect("open test Surface resource store"),
    ));
    let capability_resources =
        CapabilityResourceBroker::open(control_plane_root.join("capability-resources"))
            .expect("open test Capability resource broker");
    let surface_actions = Arc::new(
        SurfaceActionExecutor::new(
            Arc::clone(&mcp_servers),
            tool_registry.clone(),
            workflow_store.clone(),
            FrameworkRegistry::new(control_plane_root),
            control_plane_root.to_path_buf(),
            Arc::clone(&surface_instances),
            Arc::clone(&surface_resources),
            Arc::clone(&hook_bridge),
        )
        .expect("start test Surface action executor"),
    );
    let capability_runtime = Arc::new(CapabilityRuntimeHost::new(RuntimeHostLimits::default()));
    let capability_dispatch = Arc::new(CapabilityDispatchRegistry::with_core_commands(Arc::clone(
        &capability_runtime,
    )));
    DaemonRuntime {
        shutting_down: AtomicBool::new(false),
        local_art_tasks: local_art::Tasks::default(),
        offline_peers: offline_peers::OfflinePeers::new(control_plane_root).expect("offline peers"),
        projection_owner: ProjectionOwner::new(control_plane_root.to_path_buf())
            .expect("projection owner"),
        run_store: Arc::new(Mutex::new(run_store)),
        auth_token: config
            .auth_token
            .unwrap_or_else(|| TEST_DAEMON_AUTH_TOKEN.to_owned()),
        config_registry: Arc::new(built_in_registry()),
        config_store: FileDocumentStore::new(config_root),
        mcp_servers,
        tool_registry,
        workflow_store,
        canvas_workflow_root: control_plane_root.join("canvas-workflows"),
        framework_registry: FrameworkRegistry::new(&control_plane_root),
        control_plane_root: control_plane_root.to_path_buf(),
        bundled_art_sha256_allowlist: config.bundled_art_sha256_allowlist,
        hook_bridge,
        device_registry: Arc::new(Mutex::new(
            DeviceRegistryStore::new(
                control_plane_root.join("settings").join("devices.json"),
                "127.0.0.1:0".parse().expect("test daemon address"),
            )
            .expect("open test device registry"),
        )),
        live_sessions: Arc::new(LiveSessionStore::new()),
        walls: Arc::new(
            WallStore::open(&control_plane_root.join("walls")).expect("open test wall store"),
        ),
        surface_instances,
        surface_actions,
        surface_resources,
        capability_resources,
        settings: Arc::new(Mutex::new(LoomSettingsStore::new(
            control_plane_root.join("settings").join("settings.json"),
        ))),
        shared_images: Arc::new(Mutex::new(SharedImageStore::new())),
        settings_base_url,
        mcp_registry_endpoint: config.mcp_registry_endpoint,
        enable_management_ui: config.enable_management_ui,
        allow_remote_management_host: config.allow_lan_management || config.tls_terminated,
        ai_gateway,
        capability_runtime,
        capability_dispatch,
        run_store_status,
        request_executor_status: config.request_executor.status(),
        serialized_route_lock: Mutex::new(()),
        #[cfg(test)]
        serialized_route_observer: None,
        #[cfg(test)]
        request_submission_observer: None,
        #[cfg(test)]
        shutdown_observer: None,
        #[cfg(test)]
        connection_accept_observer: None,
        maintenance_observer: None,
    }
}

fn test_daemon_runtime(control_plane_root: &Path, auth_token: Option<&str>) -> DaemonRuntime {
    let mut config = DaemonConfig::localhost(0);
    if let Some(token) = auth_token {
        config = config.with_bearer_token(token);
    }
    test_daemon_runtime_from_config(control_plane_root, config)
}

fn parsed_request(
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> ParsedHttpRequest {
    let mut headers = headers
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect::<Vec<_>>();
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("host"))
    {
        headers.push(("Host".to_owned(), "127.0.0.1:8765".to_owned()));
    }
    if body.is_some()
        && !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
    {
        headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
    }
    if !headers.iter().any(|(name, _)| {
        name.eq_ignore_ascii_case("authorization") || name.eq_ignore_ascii_case("cookie")
    }) {
        headers.push((
            "Authorization".to_owned(),
            format!("Bearer {TEST_DAEMON_AUTH_TOKEN}"),
        ));
    }
    ParsedHttpRequest {
        method: method.to_owned(),
        path: path.to_owned(),
        headers,
        body: body.unwrap_or_default().to_owned(),
    }
}

fn expect_text_route_response(response: RouteResponse, expected_status: u16) -> String {
    match response {
        RouteResponse::Text { status, body }
        | RouteResponse::TextWithHeaders { status, body, .. } => {
            assert_eq!(status, expected_status, "route response body: {body}");
            body
        }
        RouteResponse::Binary { .. } => {
            panic!("expected text response with status {expected_status}")
        }
    }
}

fn expect_json_text_route_response(
    response: RouteResponse,
    expected_status: u16,
) -> serde_json::Value {
    let body = expect_text_route_response(response, expected_status);
    serde_json::from_str(&body).expect("json route body")
}

fn expect_json_result_response(
    response: Result<(u16, String)>,
    expected_status: u16,
) -> serde_json::Value {
    let (status, body) = response.expect("route result");
    assert_eq!(status, expected_status);
    serde_json::from_str(&body).expect("json result body")
}

fn start_test_otter_bridge(runtime: &DaemonRuntime, body: &str) -> serde_json::Value {
    expect_json_result_response(
        start_otter_bridge(
            body,
            &runtime.hook_bridge,
            &runtime.capability_runtime,
            &runtime.capability_resources,
            &runtime.surface_resources,
            &runtime.mcp_servers,
            &runtime.tool_registry,
            &runtime.workflow_store,
            &runtime.settings,
            &runtime.shared_images,
            &runtime.framework_registry,
            &runtime.control_plane_root,
            &runtime.run_store,
            &runtime.surface_instances,
            &runtime.surface_actions,
        ),
        200,
    )
}

fn stop_test_otter_bridge(runtime: &DaemonRuntime) -> serde_json::Value {
    expect_json_result_response(
        stop_otter_bridge(&runtime.hook_bridge, &runtime.shared_images),
        200,
    )
}

fn otter_bridge_status_value(runtime: &DaemonRuntime) -> serde_json::Value {
    expect_json_result_response(otter_bridge_status(&runtime.hook_bridge), 200)
}

/// Compiles small standalone Rust fixture binaries once per content digest across Nextest workers.
fn compile_cached_rust_fixture(source_code: &str, executable: &Path) {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let mut hasher = Sha256::new();
    hasher.update(b"loom-daemon-test-fixture-v1\0");
    hasher.update(std::env::consts::OS.as_bytes());
    hasher.update(b"\0");
    hasher.update(std::env::consts::ARCH.as_bytes());
    hasher.update(b"\0");
    hasher.update(rustc.to_string_lossy().as_bytes());
    hasher.update(b"\0");
    hasher.update(source_code.as_bytes());
    let digest = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();

    let cache_dir = std::env::temp_dir().join("loom-test-rustc-cache");
    fs::create_dir_all(&cache_dir).expect("create test rustc cache dir");
    let cache_meta = fs::symlink_metadata(&cache_dir).expect("inspect test rustc cache dir");
    assert!(
        !loom_security::metadata_has_link_semantics(&cache_meta),
        "test rustc cache directory must not use link semantics"
    );

    let ext = if cfg!(windows) { ".exe" } else { "" };
    let cached_bin = cache_dir.join(format!("daemon-fixture-{digest}{ext}"));
    if !cached_bin.is_file() {
        static BUILD_SEQ: AtomicUsize = AtomicUsize::new(1);
        let stage = cache_dir.join(format!(
            "build-{}-{}",
            std::process::id(),
            BUILD_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&stage);
        fs::create_dir_all(&stage).expect("create rustc stage dir");
        let stage_src = stage.join("fixture.rs");
        let stage_bin = stage.join(format!("fixture{ext}"));
        fs::write(&stage_src, source_code).expect("write fixture source");
        let status = Command::new(&rustc)
            .arg(&stage_src)
            .arg("-C")
            .arg("debuginfo=0")
            .arg("-o")
            .arg(&stage_bin)
            .status()
            .expect("run rustc");
        assert!(status.success(), "compile test fixture runtime");
        if !cached_bin.is_file() {
            let _ = fs::rename(&stage_bin, &cached_bin);
        }
        let _ = fs::remove_dir_all(&stage);
    }

    if let Some(parent) = executable.parent() {
        fs::create_dir_all(parent).expect("create fixture executable parent");
    }
    fs::copy(&cached_bin, executable).expect("copy cached test fixture binary");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut perms = fs::metadata(executable).expect("fixture metadata").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(executable, perms).expect("set fixture executable mode");
    }
}
