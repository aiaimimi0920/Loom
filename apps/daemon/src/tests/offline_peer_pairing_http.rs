#[test]
fn offline_peer_ip_pairing_approval_establishes_the_live_bridge() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ra = ProjectionRoot::new();
    let rb = ProjectionRoot::new();
    let (a, mut sa) = start(&ra.0);
    let (b, mut sb) = start(&rb.0);

    // Enable HTTPS LAN listeners on both Loom hubs.
    let ha_port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let hb_port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    assert_eq!(
        peer_admin(
            a,
            "PUT",
            "/v1/otter/connections/lan",
            json!({"enabled": true, "host": "127.0.0.1", "port": ha_port})
        )
        .0,
        200
    );
    assert_eq!(
        peer_admin(
            b,
            "PUT",
            "/v1/otter/connections/lan",
            json!({"enabled": true, "host": "127.0.0.1", "port": hb_port})
        )
        .0,
        200
    );

    // Loom A connects to Loom B using ONLY bare IP:Port (no manual key/cert copy-paste!).
    let connected = peer_admin(
        a,
        "POST",
        "/v1/projection-peers/connect",
        json!({ "target": format!("127.0.0.1:{hb_port}") }),
    );
    assert_eq!(connected.0, 200, "{connected:?}");
    assert_eq!(connected.1["state"]["peers"].as_array().unwrap().len(), 1);
    assert_eq!(connected.1["livePeers"][0]["online"], false);

    // Loom B sees Loom A in its pending approval queue.
    let bridge_b = peer_admin(b, "GET", "/v1/projection-peers/bridge", json!({}));
    assert_eq!(bridge_b.0, 200);
    let pending = bridge_b.1["pending"].as_array().unwrap();
    assert_eq!(pending.len(), 1);
    let id_a = pending[0]["peerId"].as_str().unwrap().to_owned();

    // Loom B approves Loom A in one click -> mutual TLS + Ed25519 trust is immediately active!
    let approved = peer_admin(
        b,
        "POST",
        "/v1/projection-peers/decisions",
        json!({ "approvePeerIds": [id_a], "rejectPeerIds": [] }),
    );
    assert_eq!(approved.0, 200);
    assert!(approved.1["pending"].as_array().unwrap().is_empty());
    assert_eq!(approved.1["livePeers"][0]["online"], true);

    let bridge_a = peer_admin(a, "GET", "/v1/projection-peers/bridge", json!({}));
    assert_eq!(bridge_a.0, 200);
    assert_eq!(bridge_a.1["livePeers"][0]["online"], true);

    sa.finish().unwrap();
    sb.finish().unwrap();
}
