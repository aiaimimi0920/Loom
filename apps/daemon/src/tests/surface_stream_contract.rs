// Synthetic events exercise the poll envelope and routing, not patch application.
#[test]
fn surface_stream_v1_produces_reviewed_device_batch_and_restart() {
    let root = tempfile::tempdir().unwrap();
    let instances = Arc::new(Mutex::new(
        SurfaceInstanceStore::new(root.path().join("instances.json")).unwrap(),
    ));
    let bridge = Arc::new(Mutex::new(OtterBridgeRuntime::new(
        root.path().join("workflows"),
    )));
    let poll = |after: usize, device: &str| -> Value {
        let (status, body) = poll_surface_stream(
            &format!("/v1/surfaces/stream?after={after}&timeoutMs=0"),
            &bridge,
            &instances,
            Some(device),
        )
        .unwrap();
        assert_eq!(status, 200);
        serde_json::from_str(&body).unwrap()
    };
    let restart = poll(100, "device-a");
    let hub = bridge.lock().unwrap().broadcast_hub.clone();
    let patch = |device, revision| {
        json!({
            "method": SURFACE_EVENT_PATCH,
            "params": {"deviceId": device, "revision": revision}
        })
        .to_string()
    };
    hub.record(&[patch("device-a", 7), patch("device-b", 8)]);
    let delivery = poll(1, "device-a");
    // The joint run can feed this exact poll output to the other checkout's test binary.
    println!("surface_stream_v1={delivery}");
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../protocol/fixtures/surface-stream.v1.json"
    ))
    .unwrap();
    for (field, actual) in [("delivery", delivery), ("restart", restart)] {
        assert_eq!(
            actual, fixture[field],
            "surface-stream.v1 {field} from {}",
            fixture["producer"]
        );
    }
    let b = poll(1, "device-b");
    assert_eq!(
        b["messages"],
        json!([{"method": SURFACE_EVENT_PATCH, "params": {"deviceId": "device-b", "revision": 8}}])
    );
    assert_eq!(poll(1, "device-c")["messages"], json!([]));
    let messages: Vec<_> = (0..=128).map(|i| patch("device-a", i)).collect();
    hub.record(&messages);
    let page = poll(3, "device-a");
    assert_eq!(page["messages"].as_array().unwrap().len(), 128);
    let tail = poll(page["next"].as_u64().unwrap() as usize, "device-a");
    assert_eq!(tail["messages"].as_array().unwrap().len(), 1);
    assert_eq!(tail["messages"][0]["params"]["revision"], 128);
}
