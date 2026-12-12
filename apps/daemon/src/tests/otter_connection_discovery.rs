#[test]
fn otter_connection_discovery_is_opt_in_and_contains_no_password_material() {
    let f = Fixture::new();
    let receiver = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    receiver
        .set_read_timeout(Some(Duration::from_millis(150)))
        .unwrap();
    let announcer = connection_discovery::start_test_announcer(
        Arc::clone(&f.devices),
        receiver.local_addr().unwrap(),
    )
    .unwrap();
    let mut packet = [0; 8192];
    announcer
        .dormant
        .recv_timeout(Duration::from_secs(2))
        .unwrap();
    assert!(receiver.recv(&mut packet).is_err());
    assert!(matches!(
        announcer.dormant.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    {
        let mut store = f.devices.lock().unwrap();
        let update = serde_json::from_value(json!({"name":"Public Loom","discoverable":false,
            "endpoint":null,"approval":"lan","password":"private-test-password"}))
        .unwrap();
        store.connection_policy = store.connection_policy.prepare_update(update).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        store
            .lan
            .update(
                serde_json::from_value(json!({"enabled":true,"host":"127.0.0.1","port":port}))
                    .unwrap(),
            )
            .unwrap();
    }
    receiver
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let size = receiver.recv(&mut packet).unwrap();
    assert!(size <= 8192);
    let info: serde_json::Value = serde_json::from_slice(&packet[..size]).unwrap();
    assert_eq!(info["protocolVersion"], "loom.connection.v1");
    assert_eq!(info["passwordRequired"], true);
    assert_eq!(info["discoverable"], true);
    assert!(info["certificate"].as_str().is_some());
    assert_eq!(
        info["loomId"],
        f.devices
            .lock()
            .unwrap()
            .connection_policy
            .public_info()
            .loom_id
    );
    for secret in ["password", "salt", "digest", "token"] {
        assert!(info.get(secret).is_none());
    }
    assert!(!String::from_utf8_lossy(&packet[..size]).contains("private-test-password"));
    drop(announcer);
}

#[test]
fn otter_connection_discovery_reuses_socket_and_tracks_committed_listener_changes() {
    let f = Fixture::new();
    let receiver = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    receiver
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let announcer = connection_discovery::start_test_announcer(
        Arc::clone(&f.devices),
        receiver.local_addr().unwrap(),
    )
    .unwrap();
    let dormant = || {
        announcer
            .dormant
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
    };
    let available = || {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    };
    let change = |enabled: bool, port: u16| {
        let settings =
            serde_json::from_value(json!({"enabled":enabled,"host":"127.0.0.1","port":port}))
                .unwrap();
        let retired = f.devices.lock().unwrap().lan.update(settings).unwrap();
        drop(retired);
    };
    let receive = |port| {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut bytes = [0; 8192];
        loop {
            assert!(Instant::now() < deadline, "missing announcement for {port}");
            let (n, peer) = receiver.recv_from(&mut bytes).unwrap();
            let packet: Value = serde_json::from_slice(&bytes[..n]).unwrap();
            assert_eq!(peer.ip(), std::net::Ipv4Addr::LOCALHOST);
            // Packets for a previously active port can already be queued in UDP.
            if packet["endpoint"] == format!("https://127.0.0.1:{port}") {
                return peer;
            }
        }
    };
    dormant();
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let failed = serde_json::from_value(json!({
        "enabled":true,"host":"127.0.0.1","port":occupied.local_addr().unwrap().port()
    }))
    .unwrap();
    {
        let mut store = f.devices.lock().unwrap();
        let (wake, notifications) = mpsc::sync_channel(1);
        let wake = Arc::new(wake);
        store.lan.watch_discovery(Arc::downgrade(&wake));
        assert!(store.lan.update(failed).is_err());
        assert!(store.lan.endpoint().is_none());
        assert!(matches!(
            notifications.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }
    let first = available();
    change(true, first);
    let peer = receive(first);
    assert_eq!(
        receive(first),
        peer,
        "active ticks should reuse the UDP socket"
    );
    let replacement = available();
    change(true, replacement);
    assert_eq!(receive(replacement), peer);
    change(false, replacement);
    dormant();
    let restarted = available();
    change(true, restarted);
    receive(restarted);
    let retired = f.devices.lock().unwrap().lan.stop();
    drop(retired);
    dormant();
    let registry = f.devices.lock().unwrap();
    drop(announcer);
    drop(registry);
}

#[test]
fn otter_connection_discovery_shutdown_does_not_wait_for_registry_lock() {
    let f = Fixture::new();
    let registry = f.devices.lock().unwrap();
    let announcer = connection_discovery::Announcer::start(Arc::clone(&f.devices)).unwrap();
    let start = Instant::now();
    drop(announcer);
    assert!(start.elapsed() < Duration::from_secs(1));
    drop(registry);
}
