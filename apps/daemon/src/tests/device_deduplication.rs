// Verifies startup and persistence deduplication of historical Otter companion records.

#[test]
fn daemon_startup_collapses_persisted_duplicate_local_otter_and_legacy_fallback_records() {
    let root = unique_temp_dir("startup-device-dedup");
    let settings_dir = root.join("settings");
    fs::create_dir_all(&settings_dir).expect("create settings directory");
    let key_for = |seed: u8| {
        let vk = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]).verifying_key();
        let pub_b64 = BASE64.encode(vk.as_bytes());
        let fp = sha256_bytes(vk.as_bytes());
        (pub_b64, fp)
    };
    let mut seeded = Vec::new();
    for idx in 1..=6_u8 {
        let (pk, fp) = key_for(idx);
        seeded.push(json!({
            "id": format!("device-dup-{idx}"),
            "name": if idx == 1 { "Otter Native" } else { "DESKTOP-MVG82SN" },
            "kind": "computer",
            "address": "otter://local",
            "approval": "approved",
            "createdAt": 1_000 + u64::from(idx) * 10,
            "lastSeenAt": 2_000 + u64::from(idx) * 10,
            "isLocal": false,
            "enabled": true,
            "publicKey": pk,
            "keyFingerprint": fp,
            "sessionEpoch": 1
        }));
    }
    let (code_pk, code_fp) = key_for(99);
    seeded.push(json!({
        "id": "device-remote-code",
        "name": "CODE",
        "kind": "computer",
        "address": "otter://connection",
        "approval": "approved",
        "createdAt": 1_500,
        "lastSeenAt": 2_500,
        "isLocal": false,
        "enabled": true,
        "publicKey": code_pk,
        "keyFingerprint": code_fp,
        "sessionEpoch": 1
    }));
    fs::write(
        settings_dir.join("devices.json"),
        serde_json::to_string_pretty(&json!({ "devices": seeded }))
            .expect("serialize seeded devices"),
    )
    .expect("write seeded devices.json");

    let server = EditionTestDaemon::start(
        DaemonConfig::localhost(0)
            .with_control_plane_root(&root)
            .with_bearer_token("dedup-secret")
            .with_bounded_request_executor(2, 8),
    );
    let port = server.port;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    write!(
        stream,
        "GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer dedup-secret\r\nConnection: close\r\n\r\n"
    )
    .expect("request /v1/devices");
    let mut raw = String::new();
    stream.read_to_string(&mut raw).expect("read /v1/devices");
    assert!(raw.starts_with("HTTP/1.1 200 "));
    let (_, body_str) = raw.split_once("\r\n\r\n").expect("http body");
    let payload: Value = serde_json::from_str(body_str).expect("parse /v1/devices");
    let non_local: Vec<&Value> = payload["devices"]
        .as_array()
        .expect("devices array")
        .iter()
        .filter(|item| item["isLocal"] != json!(true))
        .collect();
    assert_eq!(
        non_local.len(),
        2,
        "expected 1 local Otter + CODE, got {non_local:?}"
    );
    let names: Vec<&str> = non_local
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(names.contains(&"DESKTOP-MVG82SN"));
    assert!(names.contains(&"CODE"));

    server.stop();
    let persisted: Value =
        serde_json::from_slice(&fs::read(settings_dir.join("devices.json")).expect("read registry"))
            .expect("parse persisted device registry");
    let ids = |devices: &[&Value]| {
        let mut ids: Vec<_> = devices
            .iter()
            .map(|item| item["id"].as_str().expect("device ID").to_owned())
            .collect();
        ids.sort_unstable();
        ids
    };
    let persisted_non_local: Vec<_> = persisted["devices"]
        .as_array()
        .expect("persisted devices array")
        .iter()
        .filter(|item| item["isLocal"] != json!(true))
        .collect();
    assert_eq!(ids(&persisted_non_local), ids(&non_local));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn device_hierarchy_keeps_distinct_pairings_and_upgrades_explicit_local_registration() {
    let root = unique_temp_dir("m4-device-dedup");
    let server = EditionTestDaemon::start(
        DaemonConfig::localhost(0)
            .with_control_plane_root(&root)
            .with_bearer_token("m4-dedup-secret")
            .with_bounded_request_executor(4, 16),
    );
    let port = server.port;
    let localhost = format!("127.0.0.1:{port}");
    let http_json = |method: &str, path: &str, body: Option<&Value>| -> (u16, Value) {
        let payload = body
            .map(|v| serde_json::to_string(v).unwrap())
            .unwrap_or_default();
        let headers = if body.is_some() {
            format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                payload.len()
            )
        } else {
            String::new()
        };
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        let raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: {localhost}\r\nAuthorization: Bearer m4-dedup-secret\r\n{headers}Connection: close\r\n\r\n{payload}"
        );
        stream.write_all(raw.as_bytes()).expect("write");
        let mut out = String::new();
        stream.read_to_string(&mut out).expect("read");
        let (head, resp_body) = out.split_once("\r\n\r\n").expect("split http");
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (
            status,
            serde_json::from_str(resp_body).unwrap_or(Value::Null),
        )
    };

    let key_from_seed = |seed: u8| {
        BASE64.encode(
            ed25519_dalek::SigningKey::from_bytes(&[seed; 32])
                .verifying_key()
                .as_bytes(),
        )
    };

    let (s1, r1) = http_json(
        "POST",
        "/v1/devices",
        Some(&json!({
            "name": "Otter Native",
            "kind": "computer",
            "address": "otter://local",
            "publicKey": key_from_seed(11),
        })),
    );
    assert_eq!(s1, 200);
    let first_local_otter_id = r1["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["address"] == "otter://local")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let (s2, r2) = http_json(
        "POST",
        "/v1/devices",
        Some(&json!({
            "name": "LocalHostBox",
            "kind": "computer",
            "address": "otter://local",
            "publicKey": key_from_seed(12),
        })),
    );
    assert_eq!(s2, 200);
    let local_otters: Vec<_> = r2["devices"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["address"] == "otter://local")
        .collect();
    assert_eq!(local_otters.len(), 1);
    assert_eq!(local_otters[0]["id"], first_local_otter_id);
    assert_eq!(local_otters[0]["name"], "LocalHostBox");
    assert_eq!(
        http_json(
            "POST",
            "/v1/devices/requests",
            Some(&json!({ "name": "Spoof", "kind": "computer", "address": "otter://local", "publicKey": key_from_seed(13) })),
        )
        .0,
        400
    );

    assert_eq!(
        http_json(
            "POST",
            "/v1/devices",
            Some(&json!({
                "name": "Design-Laptop",
                "kind": "computer",
                "address": "hook://Design-Laptop",
                "publicKey": key_from_seed(21),
            })),
        )
        .0,
        200
    );
    assert_eq!(
        http_json(
            "POST",
            "/v1/devices",
            Some(&json!({
                "name": "design-laptop",
                "kind": "computer",
                "address": "otter://connection",
                "publicKey": key_from_seed(22),
            })),
        )
        .0,
        200
    );
    assert_eq!(
        http_json(
            "POST",
            "/v1/devices",
            Some(&json!({
                "name": "Lab-Tablet",
                "kind": "tablet",
                "address": "192.168.10.21",
                "publicKey": key_from_seed(23),
            })),
        )
        .0,
        200
    );
    assert_eq!(
        http_json(
            "POST",
            "/v1/devices",
            Some(&json!({
                "name": "Lab-Tablet",
                "kind": "tablet",
                "address": "192.168.10.22",
                "publicKey": key_from_seed(24),
            })),
        )
        .0,
        200
    );

    let (hier_status, hier_body) = http_json("GET", "/v1/devices/hierarchy", None);
    assert_eq!(hier_status, 200);
    let hosts = hier_body["hosts"].as_array().unwrap();
    assert_eq!(
        hosts.len(),
        6,
        "distinct pairings must survive a matching label"
    );

    let (proj_status, proj_body) = http_json("GET", "/v1/projection-settings", None);
    assert_eq!(proj_status, 200);
    let laptop_targets = proj_body["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| {
            t["name"]
                .as_str()
                .unwrap()
                .eq_ignore_ascii_case("design-laptop")
        })
        .count();
    assert_eq!(
        laptop_targets, 2,
        "both remote identities must remain selectable"
    );

    server.stop();
    let _ = fs::remove_dir_all(root);
}
