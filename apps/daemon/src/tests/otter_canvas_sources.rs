// Focused HTTP contract tests for multi-device and virtual-desktop Otter canvas target scoping.

#[test]
fn otter_canvas_sources_and_target_scoping_expose_devices_groups_and_walls() {
    let _guard = lock_ignoring_poison(&ENV_LOCK);
    let root = unique_temp_dir("otter-canvas-sources-root");
    let daemon = LoomDaemon::bind(
        DaemonConfig::localhost(0)
            .with_control_plane_root(&root)
            .with_bounded_request_executor(4, 16),
    )
    .expect("bind daemon");
    let port = daemon.local_addr().unwrap().port();
    let (shutdown_tx, shutdown_rx) = mpsc::channel();
    let server = thread::spawn(move || daemon.serve_until(shutdown_rx));
    let _fixture = ConcurrencyTestFixture::new(shutdown_tx, server);

    let png_data_url = format!("data:image/png;base64,{}", BASE64.encode(test_png_bytes()));
    let session_dir = unique_temp_dir("otter-canvas-target-scope");
    fs::create_dir_all(&session_dir).unwrap();
    let workspace_path = session_dir.join("workspace.json");
    fs::write(
        &workspace_path,
        serde_json::to_vec(&json!({
            "documentSchemaVersion": 1,
            "documentRevision": 42,
            "groups": [
                { "id": "grp-alpha", "name": "Desktop Alpha", "hidden": false }
            ],
            "stickers": [
                {
                    "id": "sticker-a",
                    "type": "sticker",
                    "groupId": "grp-alpha",
                    "x": 100.0,
                    "y": 120.0,
                    "w": 300.0,
                    "h": 200.0,
                    "src": png_data_url
                },
                {
                    "id": "sticker-b",
                    "type": "sticker",
                    "x": 2200.0,
                    "y": 120.0,
                    "w": 300.0,
                    "h": 200.0,
                    "src": png_data_url
                }
            ],
            "links": []
        }))
        .unwrap(),
    )
    .unwrap();
    let previous_session_path = std::env::var("LOOM_HOOK_SESSION_PATH").ok();
    std::env::set_var("LOOM_HOOK_SESSION_PATH", &workspace_path);
    clear_otter_canvas_runtime_state(None);

    let (remote_id, remote_token) = wall_http::pair(port, "Remote Studio PC");
    let (sync_status, _) = wall_http::device(
        port,
        &remote_token,
        "POST",
        &format!("/v1/otter-sync/devices/{remote_id}/canvas"),
        Some(json!({
            "documentSchemaVersion": 1,
            "documentRevision": 7,
            "stickers": [
                {
                    "id": "remote-pin-1",
                    "type": "sticker",
                    "x": 40.0,
                    "y": 60.0,
                    "w": 240.0,
                    "h": 180.0,
                    "src": png_data_url
                }
            ],
            "links": []
        })),
    );
    assert_eq!(sync_status, 200);
    let (other_remote_id, other_token) = wall_http::pair(port, "Remote Studio PC");
    assert_ne!(other_remote_id, remote_id);
    let current = || {
        otter_sync::device_canvas_snapshot(&root, &remote_id)
            .unwrap()
            .unwrap()
    };
    let first = current();
    let route = format!("/v1/otter-sync/devices/{remote_id}/canvas");
    let (denied, _) = wall_http::device(port, &other_token, "POST", &route, Some(json!({})));
    assert_eq!(denied, 403);
    assert!(Arc::ptr_eq(&first, &current()));
    assert!(otter_sync::device_canvas_snapshot(&session_dir, &remote_id)
        .unwrap()
        .is_none());
    assert!(!otter_sync::device_canvas_counts(&session_dir)
        .unwrap()
        .contains_key(&remote_id));
    assert_eq!(
        otter_sync::device_canvas_counts(&root).unwrap()[&remote_id],
        1
    );

    let endpoint_id = format!("tile-{}", "a".repeat(64));
    let output_id = format!("monitor-{}", "b".repeat(64));
    let (status, reg_state) = wall_http::device(
        port,
        &remote_token,
        "POST",
        "/v1/walls/endpoints/register",
        Some(json!({
            "baseRevision": 0,
            "endpoint": {
                "protocolVersion": "loom.wall.v1",
                "endpointId": endpoint_id,
                "deviceId": remote_id,
                "outputId": output_id,
                "pixelSize": { "width": 1920, "height": 1080 },
                "renderModes": ["image"],
                "inputCapabilities": []
            }
        })),
    );
    assert_eq!(status, 200);
    let rev = reg_state["revision"].as_u64().unwrap();
    let (wall_status, _) = wall_http::admin(
        port,
        "PUT",
        "/v1/walls/layouts",
        Some(json!({
            "baseRevision": rev,
            "layout": {
                "protocolVersion": "loom.wall.v1",
                "wallId": "vhw-remote",
                "name": "Studio Wall",
                "revision": rev + 1,
                "bounds": { "x": 0.0, "y": 0.0, "width": 1920.0, "height": 1080.0 },
                "tiles": [
                    {
                        "tileId": "tile-1",
                        "endpointId": endpoint_id,
                        "rect": { "x": 0.0, "y": 0.0, "width": 1920.0, "height": 1080.0 },
                        "rotation": "deg0"
                    }
                ],
                "placements": []
            }
        })),
    );
    assert_eq!(wall_status, 200);

    let (src_status, sources) =
        wall_http::admin(port, "GET", "/v1/hook-bridge/canvas/sources", None);
    assert_eq!(src_status, 200);
    assert_eq!(
        first
            .normalizations
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    let devices = sources["devices"].as_array().unwrap();
    assert!(devices
        .iter()
        .any(|d| d["id"] == "device:device-000-local" && d["nodeCount"] == 2));
    assert!(devices
        .iter()
        .any(|d| d["id"] == format!("device:{remote_id}") && d["nodeCount"] == 1));
    assert!(devices.iter().any(|d| {
        d["id"] == format!("device:{other_remote_id}")
            && d["isLocal"] == false
            && d["nodeCount"] == 0
    }));
    let desktops = sources["desktops"].as_array().unwrap();
    assert!(desktops
        .iter()
        .any(|d| d["id"] == "group:grp-alpha" && d["name"] == "Desktop Alpha"));
    assert!(desktops
        .iter()
        .any(|d| d["id"] == "wall:vhw-remote" && d["name"] == "Studio Wall"));

    let (_, group_canvas) = wall_http::admin(
        port,
        "GET",
        "/v1/hook-bridge/canvas?target=group%3Agrp-alpha",
        None,
    );
    assert_eq!(group_canvas["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(group_canvas["nodes"][0]["id"], "sticker-a");

    let (_, remote_canvas) = wall_http::admin(
        port,
        "GET",
        &format!("/v1/hook-bridge/canvas?target=device%3A{remote_id}"),
        None,
    );
    assert_eq!(remote_canvas["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(remote_canvas["nodes"][0]["id"], "remote-pin-1");
    let preview_url = remote_canvas["nodes"][0]["previewUrl"].as_str().unwrap();
    assert!(preview_url.contains("target=device%3A"));
    let poll = |token: &str| {
        format!("/v1/hook-bridge/canvas?target=device%3A{remote_id}&ifCanvasToken={token}")
    };
    let (status, initial) = wall_http::admin(port, "GET", &poll("initial"), None);
    assert_eq!(status, 200);
    assert_eq!(initial["snapshot"], remote_canvas);
    let token = initial["canvasToken"].as_str().unwrap();
    let (status, unchanged) = wall_http::admin(port, "GET", &poll(token), None);
    assert_eq!(status, 200);
    assert_eq!(unchanged, json!({"unchanged":true}));
    let (status, denied) = wall_http::device(port, &remote_token, "GET", &poll(token), None);
    assert!(matches!(status, 401 | 403));
    assert!(denied.get("unchanged").is_none());

    let (status, other_canvas) = wall_http::admin(
        port,
        "GET",
        &format!("/v1/hook-bridge/canvas?target=device%3A{other_remote_id}"),
        None,
    );
    assert_eq!(status, 200);
    assert!(other_canvas["nodes"].as_array().unwrap().is_empty());

    let (_, wall_canvas) = wall_http::admin(
        port,
        "GET",
        "/v1/hook-bridge/canvas?target=wall%3Avhw-remote",
        None,
    );
    assert_eq!(wall_canvas["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(wall_canvas["nodes"][0]["id"], "remote-pin-1");

    let old = Arc::downgrade(&first);
    let (replaced, _) = wall_http::device(
        port,
        &remote_token,
        "POST",
        &route,
        Some(json!({"stickers":[{"id":"remote-pin-2"}],"links":[]})),
    );
    assert_eq!(replaced, 200);
    let (status, changed) = wall_http::admin(port, "GET", &poll(token), None);
    assert_eq!(status, 200);
    assert_eq!(changed["snapshot"]["nodes"][0]["id"], "remote-pin-2");
    assert_ne!(changed["canvasToken"], token);
    let next = current();
    assert!(!Arc::ptr_eq(&first, &next));
    let target = format!("device:{remote_id}");
    assert_eq!(
        first.document(&target).unwrap().snapshot.nodes[0].id,
        "remote-pin-1"
    );
    assert_eq!(
        next.document(&target).unwrap().snapshot.nodes[0].id,
        "remote-pin-2"
    );
    drop(first);
    assert!(old.upgrade().is_none());

    restore_env("LOOM_HOOK_SESSION_PATH", previous_session_path);
    clear_otter_canvas_runtime_state(None);
    drop(_fixture);
    remove_test_dir(&session_dir);
    remove_test_dir(&root);
}
