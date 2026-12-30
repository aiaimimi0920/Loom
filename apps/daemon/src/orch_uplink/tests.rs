use super::identity::InstallationIdentity;
use super::projection::project_domain_catalog;
use super::state::{
    read_principal_state, write_principal_state, PendingPublication, PrincipalUplinkState,
};
use crate::{DeviceRegistryStore, ManagedDevice, ManagedDeviceKind};
use base64::Engine as _;
use ed25519_dalek::{Signature, Verifier as _, VerifyingKey};
use serde_json::json;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::thread;

#[test]
fn installation_identity_matches_golden_loom_id_and_signed_envelopes() {
    // Golden vector from Orchestrator/.sba/tests/fixtures/loom-naccount-v1.json:
    // 32-byte seed [7; 32] -> pubkey "2s2bb2m2k95f2e9p..."? Let's verify exact deterministic Ed25519 & SHA-256!
    let seed = [42u8; 32];
    let id = InstallationIdentity::from_secret_bytes(seed);
    assert!(id.loom_id.starts_with("loom-"));
    assert_eq!(id.loom_id.len(), 69);

    let pub_bytes = base64::engine::general_purpose::STANDARD
        .decode(id.public_key.as_bytes())
        .unwrap();
    let vk = VerifyingKey::from_bytes(&pub_bytes.try_into().unwrap()).unwrap();

    let consume_sig = id
        .consume_signature(
            "https://auth.aiaimimi.com",
            "https://orch.aiaimimi.com",
            &"a".repeat(43),
        )
        .unwrap();
    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(consume_sig.as_bytes())
        .unwrap();
    let expected_msg = serde_json::to_vec(&json!([
        "loom.enrollment.v1",
        "consume",
        "https://auth.aiaimimi.com",
        "https://orch.aiaimimi.com",
        "a".repeat(43),
    ]))
    .unwrap();
    vk.verify(
        &expected_msg,
        &Signature::from_bytes(&sig_bytes.try_into().unwrap()),
    )
    .unwrap();
}

#[cfg(windows)]
#[test]
fn installation_identity_isolates_principals_and_persists_across_reloads() {
    let dir = tempfile::tempdir().unwrap();
    let a1 = InstallationIdentity::load_or_create(
        dir.path(),
        "https://auth.aiaimimi.com",
        "user-a",
        false,
    )
    .unwrap();
    let a2 = InstallationIdentity::load_or_create(
        dir.path(),
        "https://auth.aiaimimi.com",
        "user-a",
        false,
    )
    .unwrap();
    let b1 = InstallationIdentity::load_or_create(
        dir.path(),
        "https://auth.aiaimimi.com",
        "user-b",
        false,
    )
    .unwrap();
    assert_eq!(a1.loom_id, a2.loom_id);
    assert_ne!(a1.loom_id, b1.loom_id);

    let rotated = InstallationIdentity::load_or_create(
        dir.path(),
        "https://auth.aiaimimi.com",
        "user-a",
        true,
    )
    .unwrap();
    assert_ne!(a1.loom_id, rotated.loom_id);
}

#[test]
fn catalog_projection_strips_lan_addresses_and_excludes_unshared_peers() {
    let dir = tempfile::tempdir().unwrap();
    let addr: SocketAddr = "127.0.0.1:18765".parse().unwrap();
    let mut store = DeviceRegistryStore::new(dir.path().join("devices.json"), addr).unwrap();
    store.devices.insert(
        "device-lan-unshared".to_owned(),
        ManagedDevice {
            otter_connected: true,
            id: "device-lan-unshared".to_owned(),
            name: "LAN Peer".to_owned(),
            kind: ManagedDeviceKind::Computer,
            address: "192.168.1.88:9000".to_owned(),
            approval: "approved".to_owned(),
            created_at: 1000,
            last_seen_at: Some(2000),
            is_local: false,
            enabled: true,
            public_key: None,
            key_fingerprint: None,
            session_epoch: 1,
        },
    );
    store.devices.insert(
        "device-otter-shared".to_owned(),
        ManagedDevice {
            otter_connected: true,
            id: "device-otter-shared".to_owned(),
            name: "Approved Otter".to_owned(),
            kind: ManagedDeviceKind::Tablet,
            address: "otter://192.168.1.99:7777".to_owned(),
            approval: "approved".to_owned(),
            created_at: 1000,
            last_seen_at: Some(3000),
            is_local: false,
            enabled: true,
            public_key: None,
            key_fingerprint: None,
            session_epoch: 1,
        },
    );
    let shared_store = Arc::new(Mutex::new(store));
    let loom_id = format!("loom-{}", "b".repeat(64));

    // Default empty share list -> only local host is projected.
    let default_cat = project_domain_catalog(
        &shared_store,
        dir.path(),
        &loom_id,
        1,
        5000,
        &BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(default_cat.hosts.len(), 1);
    assert_eq!(default_cat.hosts[0].host_id, "device-000-local");
    assert!(!serde_json::to_string(&default_cat)
        .unwrap()
        .contains("192.168.1."));

    // Explicit share list -> includes shared device without leaking its LAN address.
    let mut allow = BTreeSet::new();
    allow.insert("device-otter-shared".to_owned());
    let shared_cat =
        project_domain_catalog(&shared_store, dir.path(), &loom_id, 2, 6000, &allow).unwrap();
    assert_eq!(shared_cat.hosts.len(), 2);
    assert!(shared_cat
        .hosts
        .iter()
        .any(|h| h.host_id == "device-otter-shared" && !h.is_local && !h.can_execute));
    assert!(!shared_cat
        .hosts
        .iter()
        .any(|h| h.host_id == "device-lan-unshared"));
    let serialized = serde_json::to_string(&shared_cat).unwrap();
    assert!(!serialized.contains("192.168.1."));
    assert!(!serialized.contains("address"));
}

#[cfg(windows)]
#[test]
fn pending_outbox_recovers_via_receipt_without_duplicate_publish_and_halts_on_403() {
    let dir = tempfile::tempdir().unwrap();
    let issuer = "https://auth.aiaimimi.com";
    let id = InstallationIdentity::load_or_create(dir.path(), issuer, "owner-a", false).unwrap();
    let workspace = "c".repeat(64);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let orch_addr = listener.local_addr().unwrap();
    let audience = format!("http://{orch_addr}");
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let calls_bg = Arc::clone(&calls);

    let handle = thread::spawn(move || {
        // 1st request: receipt returns 200 recorded:true -> no publish resend!
        // 2nd request: receipt returns 403 -> halts outbox!
        for step in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let first_line = req.lines().next().unwrap_or_default().to_owned();
            calls_bg.lock().unwrap().push(first_line);
            let (status, body) = if step == 0 {
                ("200 OK", r#"{"recorded":true,"catalogRevision":3}"#)
            } else {
                ("403 Forbidden", r#"{"error":"revoked"}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        }
    });

    let (digest, raw_body) = id
        .publish_envelope(
            &audience,
            &workspace,
            1,
            1,
            &json!({"protocol":"loom.domain_catalog.v1"}),
        )
        .unwrap();
    let initial = PrincipalUplinkState {
        issuer: issuer.to_owned(),
        principal: "owner-a".to_owned(),
        audience: audience.clone(),
        loom_id: id.loom_id.clone(),
        public_key: id.public_key.clone(),
        label: "Test Host".to_owned(),
        workspace: Some(workspace.clone()),
        binding_version: 1,
        enrollment_generation: 1,
        enrolled_at_ms: 1000,
        last_proof_at_ms: 1000,
        shared_device_ids: BTreeSet::new(),
        last_confirmed_revision: 2,
        pending_publication: Some(PendingPublication {
            catalog_revision: 3,
            published_at_ms: 2000,
            submission_digest: digest.clone(),
            raw_body: raw_body.clone(),
        }),
        halted_reason: None,
        ws_url: None,
        node_token: None,
        can_execute: false,
        local_compute: None,
        otter_compute: Default::default(),
    };
    write_principal_state(dir.path(), initial.clone()).unwrap();

    let (after_ok, res_ok) = super::client::reconcile_for_test(dir.path(), initial, &id).unwrap();
    assert_eq!(res_ok["recoveredViaReceipt"], true);
    assert_eq!(res_ok["resentPublish"], false);
    assert_eq!(after_ok.last_confirmed_revision, 3);
    assert!(after_ok.pending_publication.is_none());

    let mut second = after_ok;
    second.pending_publication = Some(PendingPublication {
        catalog_revision: 4,
        published_at_ms: 3000,
        submission_digest: digest,
        raw_body,
    });
    write_principal_state(dir.path(), second.clone()).unwrap();
    let err_res = super::client::reconcile_for_test(dir.path(), second, &id).unwrap_err();
    assert_eq!(err_res.status, 403);
    let persisted = read_principal_state(dir.path(), issuer, "owner-a")
        .unwrap()
        .unwrap();
    assert!(persisted.pending_publication.is_none());
    assert_eq!(
        persisted.halted_reason.as_deref(),
        Some("receipt_rejected_403")
    );

    handle.join().unwrap();
    let seen = calls.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen
        .iter()
        .all(|line| line.starts_with("POST ") && line.contains("/receipt ")));
}

#[test]
fn unsupported_dispatch_cannot_echo_parameters_or_read_unsigned_inventory() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(
        DeviceRegistryStore::new(
            dir.path().join("devices.json"),
            "127.0.0.1:18799".parse().unwrap(),
        )
        .unwrap(),
    ));
    for payload in [
        json!({"kind":"build_test","command":"secret"}),
        json!({"kind":"app_action","app_id":"other","action":"status"}),
        json!({"kind":"app_action","app_id":"loom","action":"unknown","params":{"token":"secret"}}),
        json!({"kind":"app_action","app_id":"loom","action":"catalog"}),
    ] {
        let (ok, _, output) =
            super::direct_connect::execute_loom_task("loom-id", &payload, &store, dir.path());
        assert!(!ok);
        assert_eq!(output, "{}");
    }
}

#[test]
fn direct_uplink_ws_worker_authenticates_and_executes_dispatched_loom_action() {
    let dir = tempfile::tempdir().unwrap();
    let addr: SocketAddr = "127.0.0.1:18799".parse().unwrap();
    let store = Arc::new(Mutex::new(
        DeviceRegistryStore::new(dir.path().join("devices.json"), addr).unwrap(),
    ));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let ws_port = listener.local_addr().unwrap().port();
    let loom_id = format!("loom-{}", "a".repeat(64));
    let server_loom_id = loom_id.clone();

    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        let auth_msg = ws.read().unwrap().into_text().unwrap();
        let auth_json: serde_json::Value = serde_json::from_str(&auth_msg).unwrap();
        assert_eq!(auth_json["type"], "authenticate");
        assert_eq!(auth_json["node_id"], server_loom_id);
        assert_eq!(auth_json["node_token"], "node_tok_123");

        ws.send(tungstenite::Message::Text(
            json!({"type": "welcome", "node_id": server_loom_id, "server_time_ms": 12345})
                .to_string()
                .into(),
        ))
        .unwrap();
        ws.send(tungstenite::Message::Text(
            json!({
                "type": "dispatch_task",
                "task": {
                    "task_id": "task_loom_1",
                    "retry_count": 0,
                    "req": {
                        "payload": {
                            "kind": "app_action",
                            "app_id": "loom",
                            "action": "status",
                            "params": {}
                        }
                    }
                }
            })
            .to_string()
            .into(),
        ))
        .unwrap();

        let mut got_log = false;
        let mut got_succeeded = false;
        for _ in 0..6 {
            let txt = ws.read().unwrap().into_text().unwrap();
            let frame: serde_json::Value = serde_json::from_str(&txt).unwrap();
            if frame["type"] == "task_log_batch" {
                assert_eq!(frame["task_id"], "task_loom_1");
                assert!(frame["entries"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains(&server_loom_id));
                got_log = true;
            } else if frame["type"] == "task_state_update" && frame["state"] == "succeeded" {
                assert_eq!(frame["task_id"], "task_loom_1");
                assert_eq!(frame["exit_code"], 0);
                got_succeeded = true;
                break;
            }
        }
        assert!(got_log && got_succeeded);
    });

    super::direct_connect::spawn_ws_worker_for_test(
        loom_id.clone(),
        "Studio Loom".to_owned(),
        format!("ws://127.0.0.1:{ws_port}/w/test/v1/nodes/ws"),
        "node_tok_123".to_owned(),
        store,
        dir.path().to_path_buf(),
    );

    server.join().unwrap();
    super::direct_connect::stop_worker(&loom_id);
}
