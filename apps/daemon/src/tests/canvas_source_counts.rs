// Exercise discovery against the same projections as the actual target reader.
#[test]
fn canvas_source_counts_follow_projection_lifecycle_and_empty_sync_override() {
    let _guard = lock_ignoring_poison(&ENV_LOCK);
    let root = ProjectionRoot::new();
    let _session = TestEnvOverride::canvas_session(&root.0.join("workspace.json"));
    let (port, _server) = start(&root.0);
    let sender = Identity::pair(port, "Canvas sender");
    let receiver = Identity::pair(port, "Canvas receiver");
    let snapshot = png(10);
    let create = || {
        let envelope = sender.invitation(&snapshot, unix_time_millis() + 300_000);
        let body = json!({"envelope": envelope, "snapshot": snapshot});
        assert_eq!(sender.post(port, "create", body).0, 200);
        envelope
    };
    let check = |sent: usize, received: usize| {
        let (status, sources) =
            wall_http::admin(port, "GET", "/v1/hook-bridge/canvas/sources", None);
        assert_eq!(status, 200);
        for (id, expected) in [(&sender.id, sent), (&receiver.id, received)] {
            let device = sources["devices"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["deviceId"] == id.as_str())
                .unwrap();
            assert_eq!(device["online"], true);
            assert_eq!(device["nodeCount"], expected);
            let path = format!("/v1/hook-bridge/canvas?target=device%3A{id}");
            let (status, canvas) = wall_http::admin(port, "GET", &path, None);
            assert_eq!(status, 200);
            assert_eq!(canvas["nodes"].as_array().unwrap().len(), expected);
        }
    };
    let first = create();
    check(1, 0);
    assert_eq!(
        receiver
            .post(port, "accept", acceptance(&first, "target"))
            .0,
        200
    );
    create(); // Two projection records can refer to the same source unit.
    check(2, 1);
    let path = format!("/v1/otter-sync/devices/{}/canvas", sender.id);
    let empty = json!({"stickers": [], "links": []});
    assert_eq!(
        wall_http::device(port, &sender.token, "POST", &path, Some(empty)).0,
        200
    );
    check(0, 1);
    let unlink = json!({"projectionId": first.projection_id});
    assert_eq!(receiver.post(port, "unlink", unlink).0, 200);
    check(0, 0);
}

#[test]
fn canvas_source_counts_self_projection_once_and_filters_unlisted_devices() {
    let root = ProjectionRoot::new();
    let daemon =
        LoomDaemon::bind(DaemonConfig::localhost(0).with_control_plane_root(&root.0)).unwrap();
    let registry = &daemon.runtime.device_registry;
    let sender = Identity {
        id: "sender".into(),
        key: SigningKey::from_bytes(&loom_security::os_random_bytes()),
        token: String::new(),
    };
    let snapshot = png(10);
    let envelope = sender.invitation(&snapshot, 300_001);
    let id = envelope.projection_id.clone();
    let mut store = registry.lock().unwrap();
    store
        .projections
        .create(envelope, snapshot, 1, 1, None)
        .unwrap();
    store.projections.records.get_mut(&id).unwrap().receiver = Some(sender.id.clone());
    drop(store);
    let devices = [LogicalCanvasDevice {
        id: sender.id,
        is_local: false,
        name: "Sender".into(),
        online: false,
        local_alias_ids: vec![],
    }];
    let counts = projected_canvas_counts(&devices, &BTreeMap::new(), registry).unwrap();
    assert_eq!(counts["sender"], 1);
    registry
        .lock()
        .unwrap()
        .projections
        .records
        .get_mut(&id)
        .unwrap()
        .receiver = Some("unknown".into());
    let counts = projected_canvas_counts(&devices, &BTreeMap::new(), registry).unwrap();
    assert_eq!(counts.len(), 1);
    assert_eq!(counts["sender"], 1);
}

#[test]
#[ignore = "manual timing of the canvas sources handler, including display enumeration and JSON"]
fn canvas_source_counts_cost() {
    let _guard = lock_ignoring_poison(&ENV_LOCK);
    let root = ProjectionRoot::new();
    let _session = TestEnvOverride::canvas_session(&root.0.join("workspace.json"));
    let daemon =
        LoomDaemon::bind(DaemonConfig::localhost(0).with_control_plane_root(&root.0)).unwrap();
    let registry = &daemon.runtime.device_registry;
    let sample = |records: usize| {
        let read = || list_otter_canvas_sources(registry, &daemon.runtime.walls, &root.0).unwrap();
        let (status, body) = read();
        assert_eq!(status, 200);
        let response: Value = serde_json::from_str(&body).unwrap();
        let devices = response["devices"].as_array().unwrap();
        assert_eq!(devices.len(), 17);
        assert!(devices
            .iter()
            .skip(1)
            .all(|d| d["nodeCount"] == records / 8));
        let mut times = Vec::new();
        for _ in 0..51 {
            let start = std::time::Instant::now();
            std::hint::black_box(read());
            times.push(start.elapsed());
        }
        times.sort_unstable();
        eprintln!(
            "devices=16 records={records} samples=51 median={:?} p95={:?}",
            times[25], times[48]
        );
    };
    let mut store = registry.lock().unwrap();
    let template = store.devices.values().find(|d| d.is_local).unwrap().clone();
    for i in 0..16 {
        let id = format!("remote-{i}");
        store.devices.insert(
            id.clone(),
            ManagedDevice {
                id,
                is_local: false,
                enabled: true,
                approval: "approved".into(),
                address: "127.0.0.1".into(),
                ..template.clone()
            },
        );
    }
    drop(store);
    sample(0);
    let mut store = registry.lock().unwrap();
    for i in 0..8 {
        let sender = Identity {
            id: format!("remote-{i}"),
            key: SigningKey::from_bytes(&loom_security::os_random_bytes()),
            token: String::new(),
        };
        for _ in 0..4 {
            let snapshot = png(10);
            let envelope = sender.invitation(&snapshot, 300_001);
            let id = envelope.projection_id.clone();
            store
                .projections
                .create(envelope, snapshot, 1, 1, None)
                .unwrap();
            let record = store.projections.records.get_mut(&id).unwrap();
            record.receiver = Some(format!("remote-{}", i + 8));
            // Model 256 KiB of encoded image data in memory only, outside the timed loop.
            record.snapshot.image_base64 = "A".repeat(256 * 1024);
        }
    }
    drop(store);
    sample(32);
}
