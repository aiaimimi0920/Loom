//! Exercise the LAN lease boundary without a Hub, publisher or running executor.
use super::*;
use crate::{ActiveDeviceSession, DeviceRegistryStore, ManagedDevice};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::{
    fs,
    sync::{atomic::AtomicBool, Arc, Mutex},
};

const HOST: &str = "device-otter-test";

fn poll() -> Value {
    json!({"protocol":"orch.otter.v1", "deviceId":HOST, "loomId":"loom-test",
        "machine":"a".repeat(64), "session":"b".repeat(32), "seq":7,
        "platform":PLATFORM, "status":"preparing", "herdr":false})
}

fn decode(value: Value) -> wire::Poll {
    serde_json::from_value(value).unwrap()
}

#[test]
fn poll_rejects_extra_authority_and_malformed_identity_or_status() {
    let raw = poll().to_string();
    let duplicate = format!(r#"{{"seq":8,{}"#, &raw[1..]);
    assert!(parse_body::<wire::Poll>(&duplicate).is_err());
    for key in [
        "url",
        "publicKey",
        "nodeToken",
        "command",
        "projectsRoot",
        "enabled",
    ] {
        let mut input = poll();
        input[key] = json!("untrusted");
        assert!(
            parse_body::<wire::Poll>(&input.to_string()).is_err(),
            "{key}"
        );
    }
    let mut valid = poll();
    valid["grantId"] = json!("c".repeat(32));
    valid["code"] = json!("orch_cache_unavailable");
    valid["version"] = json!("1.2.3");
    valid["frame"] = json!("x".repeat(1024 * 1024));
    decode(valid.clone()).check(HOST).unwrap();
    valid["frame"] = Value::Null;
    for (key, bad) in [
        ("deviceId", json!("another")),
        ("protocol", json!("orch.otter.v2")),
        ("loomId", json!("a".repeat(129))),
        ("platform", json!("a".repeat(49))),
        ("platform", json!("windows\n")),
        ("machine", json!("A".repeat(64))),
        ("seq", json!(u64::MAX)),
        ("session", json!("b".repeat(31))),
        ("grantId", json!("g".repeat(32))),
        ("status", json!("ready")),
        ("version", json!("v1")),
        ("code", json!("orch_error\nprivate")),
        ("code", json!("raw_exception")),
        ("code", json!(format!("orch_{}", "a".repeat(60)))),
        ("frame", json!("")),
        ("frame", json!("x".repeat(1024 * 1024 + 1))),
        ("sha256", json!("a".repeat(64))),
        ("offset", json!(0)),
    ] {
        let mut input = valid.clone();
        input[key] = bad;
        let e = decode(input).check(HOST).unwrap_err();
        assert_eq!(
            (e.status, e.code),
            (400, "orch_otter_input_invalid"),
            "{key}"
        );
    }
    valid["sha256"] = json!("A".repeat(64));
    valid["offset"] = json!(0);
    assert_eq!(
        decode(valid).check(HOST).unwrap_err().code,
        "orch_otter_input_invalid"
    );
}

#[test]
fn discovery_cannot_reset_relay_or_fetch_bytes_without_a_grant() {
    decode(poll()).check(HOST).unwrap();
    for operation in [
        json!({"reset":true}),
        json!({"frame":"{}"}),
        json!({"sha256":"a".repeat(64), "offset":0}),
    ] {
        let mut input = poll();
        input
            .as_object_mut()
            .unwrap()
            .extend(operation.as_object().unwrap().clone());
        let e = decode(input.clone()).check(HOST).unwrap_err();
        assert_eq!((e.status, e.code), (403, DENIED));
        input["grantId"] = json!("c".repeat(32));
        decode(input).check(HOST).unwrap();
    }
}

#[test]
fn chunk_uses_aligned_bounded_blocks_and_rechecks_the_cache() {
    const BLOCK: usize = 384 * 1024;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("payload");
    let mut bytes = vec![0xff; BLOCK];
    bytes.extend_from_slice(b"last");
    fs::write(&path, &bytes).unwrap();
    let mut pkg = package::Package {
        manifest: serde_json::from_value(
            json!({"protocol":"orch.loom-node.v1", "platform":PLATFORM,
            "version":"1.0.0", "size":bytes.len(), "sha256":crate::sha256_bytes(&bytes),
            "signature":"not-used-by-chunk"}),
        )
        .unwrap(),
        path,
        hit: true,
    };
    for (offset, expected) in [(0, &bytes[..BLOCK]), (BLOCK, &bytes[BLOCK..])] {
        let chunk = batch::chunk(&pkg, offset as u64).unwrap();
        assert_eq!(chunk.as_object().unwrap().len(), 2);
        assert_eq!(chunk["offset"], offset);
        assert!(chunk["data"] == STANDARD.encode(expected));
    }
    for offset in [1, BLOCK as u64 + 1, 2 * BLOCK as u64, u64::MAX] {
        let e = batch::chunk(&pkg, offset).unwrap_err();
        assert_eq!((e.status, e.code), (400, "orch_otter_offset_invalid"));
    }
    fs::write(&pkg.path, &bytes[..BLOCK]).unwrap();
    assert_eq!(
        batch::chunk(&pkg, 0).unwrap_err().code,
        "orch_cache_unavailable"
    );
    #[cfg(unix)]
    {
        fs::write(&pkg.path, &bytes).unwrap();
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&pkg.path, &alias).unwrap();
        pkg.path = alias;
        assert_eq!(
            batch::chunk(&pkg, 0).unwrap_err().code,
            "orch_cache_unavailable"
        );
    }
    pkg.path = dir.path().to_owned();
    assert_eq!(
        batch::chunk(&pkg, 0).unwrap_err().code,
        "orch_cache_unavailable"
    );
}

#[test]
fn unshare_persists_revocation_and_reshare_never_restores_the_old_grant() {
    let dir = tempfile::tempdir().unwrap();
    let grant = |id: &str| Grant {
        epoch: 7,
        key: "paired-key".into(),
        machine: None,
        grant_id: id.repeat(32),
        batch: "c".repeat(32),
        manifest: None,
        refresh: true,
    };
    let owner = Owner {
        issuer: "https://issuer.test".into(),
        principal: "owner".into(),
        shared_device_ids: [HOST.into(), "peer".into()].into(),
        otter_compute: [(HOST.into(), grant("a")), ("peer".into(), grant("b"))].into(),
        ..Default::default()
    };
    let load = || {
        state::read_principal_state(dir.path(), "https://issuer.test", "owner")
            .unwrap()
            .unwrap()
    };
    state::write_principal_state(dir.path(), owner).unwrap();
    let mut saved = load();
    assert_eq!(saved.otter_compute.len(), 2);
    saved.shared_device_ids.remove(HOST);
    let revoked = state::write_principal_state(dir.path(), saved).unwrap();
    assert!(!revoked.otter_compute.contains_key(HOST));
    let mut saved = load();
    assert!(!saved.otter_compute.contains_key(HOST));
    saved.shared_device_ids.insert(HOST.into());
    state::write_principal_state(dir.path(), saved).unwrap();
    let saved = load();
    assert!(saved.shared_device_ids.contains(HOST));
    assert_eq!(saved.otter_compute.len(), 1);
    assert_eq!(saved.otter_compute["peer"].grant_id, "b".repeat(32));
}

fn registry(path: &Path) -> DeviceRegistryStore {
    let mut store = DeviceRegistryStore::new(
        path.join("devices.json"),
        "127.0.0.1:18765".parse().unwrap(),
    )
    .unwrap();
    let device = ManagedDevice {
        id: HOST.into(),
        name: "Peer".into(),
        address: "otter://peer".into(),
        kind: ManagedDeviceKind::Computer,
        otter_connected: true,
        is_local: false,
        enabled: true,
        approval: "approved".into(),
        created_at: 1,
        last_seen_at: None,
        public_key: Some("paired-key".into()),
        key_fingerprint: None,
        session_epoch: 7,
    };
    store.devices.insert(HOST.into(), device);
    store
}

#[test]
fn signed_catalog_and_node_follow_grant_not_package_or_restart() {
    use super::super::projection::project_owner_catalog;
    let dir = tempfile::tempdir().unwrap();
    let registry = Arc::new(Mutex::new(registry(dir.path())));
    let mut owner = Owner {
        issuer: "https://issuer.test".into(),
        principal: "owner".into(),
        loom_id: format!("loom-{}", "1".repeat(64)),
        binding_version: 2,
        enrollment_generation: 3,
        shared_device_ids: [HOST.into()].into(),
        ..Default::default()
    };
    let catalog = |s: &Owner| {
        let projected = project_owner_catalog(&registry, dir.path(), s, 1, 5000).unwrap();
        serde_json::to_value(projected).unwrap()
    };
    let legacy = catalog(&owner);
    assert!(!legacy.to_string().contains("computeEpoch"));
    let legacy_node = tunnel::node_id(&owner, HOST);
    assert_eq!(
        legacy_node,
        "orch-loom-18a32655c5634b5d10075e42028c061062a9723900fd635134d819c6a2d3069c"
    );
    let mut grant = Grant {
        epoch: 7,
        key: "paired-key".into(),
        machine: None,
        grant_id: "b".repeat(32),
        batch: "c".repeat(32),
        manifest: None,
        refresh: false,
    };
    owner.otter_compute.insert(HOST.into(), grant.clone());
    let enabled = catalog(&owner);
    let node = tunnel::node_id(&owner, HOST);
    assert_eq!(
        node,
        "orch-loom-b7864083ad031a020f84b921b498de2df97f319227cf749ced59c586f9cc7b05"
    );
    let mut expected = legacy.clone();
    let peer = expected["hosts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|h| h["hostId"] == HOST)
        .unwrap();
    peer["computeEpoch"] =
        json!("bdb339768bc5e4fecbe55a442056919b2b325907d49bcbf3bf8de13781996a83");
    assert_eq!(enabled, expected); // No local epoch, grant ID or other metadata.

    grant.batch = "d".repeat(32);
    grant.refresh = true;
    owner.otter_compute.insert(HOST.into(), grant.clone());
    state::write_principal_state(dir.path(), owner).unwrap();
    let mut recovered = state::read_principal_state(dir.path(), "https://issuer.test", "owner")
        .unwrap()
        .unwrap();
    assert_eq!(catalog(&recovered), enabled);
    assert_eq!(tunnel::node_id(&recovered, HOST), node);
    recovered.otter_compute.remove(HOST);
    assert_eq!(catalog(&recovered), legacy);
    assert_eq!(tunnel::node_id(&recovered, HOST), legacy_node);
    grant.grant_id = "e".repeat(32);
    recovered.otter_compute.insert(HOST.into(), grant);
    assert_ne!(catalog(&recovered), enabled);
    assert_ne!(tunnel::node_id(&recovered, HOST), node);
}

#[test]
fn only_approved_keyed_remote_computers_are_compute_identities() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = registry(dir.path());
    assert_eq!(identity(&store, HOST).unwrap(), (7, "paired-key".into()));
    assert_eq!(identity(&store, "missing").unwrap_err().code, DENIED);
    let peer = store.devices[HOST].clone();
    for bad in [
        ManagedDevice {
            is_local: true,
            ..peer.clone()
        },
        ManagedDevice {
            address: "  OTTER://LOCAL ".into(),
            ..peer.clone()
        },
        ManagedDevice {
            kind: ManagedDeviceKind::Tablet,
            ..peer.clone()
        },
        ManagedDevice {
            enabled: false,
            ..peer.clone()
        },
        ManagedDevice {
            approval: "pending".into(),
            ..peer.clone()
        },
        ManagedDevice {
            public_key: None,
            ..peer
        },
    ] {
        store.devices.insert(HOST.into(), bad);
        let e = identity(&store, HOST).unwrap_err();
        assert_eq!((e.status, e.code), (403, DENIED));
    }
}

#[test]
fn route_rechecks_the_device_session_even_when_the_dispatcher_supplied_an_actor() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = registry(dir.path());
    let mut input = poll();
    input["loomId"] = json!(store.connection_info().loom_id);
    for (token, id, epoch, revoked, expires) in [
        ("valid", HOST, 7, false, u64::MAX),
        ("expired", HOST, 7, false, 0),
        ("revoked", HOST, 7, true, u64::MAX),
        ("stale", HOST, 6, false, u64::MAX),
        ("other", "another", 7, false, u64::MAX),
    ] {
        store.sessions.insert(
            crate::sha256_bytes(token.as_bytes()),
            ActiveDeviceSession {
                device_id: id.into(),
                last_activity_at_ms: 1,
                expires_at_ms: expires,
                session_epoch: epoch,
                used_nonces: BTreeSet::new(),
                revoked: Arc::new(AtomicBool::new(revoked)),
            },
        );
    }
    let registry = Arc::new(Mutex::new(store));
    let request = |body: &Value, actor, method: &str, token: &str| {
        let req = ParsedHttpRequest {
            method: method.into(),
            path: ROUTE.into(),
            headers: vec![("Authorization".into(), format!("Device {token}"))],
            body: body.to_string(),
        };
        let (status, raw) = route_device(&req, actor, &registry, dir.path()).unwrap();
        (status, serde_json::from_str::<Value>(&raw).unwrap())
    };
    // No NAccount enrollment: a legitimate device gets only a disabled envelope.
    assert_eq!(
        request(&input, Some(HOST), "POST", "valid"),
        (
            200,
            json!({"protocol":"orch.otter.v1", "loomId":input["loomId"], "deviceId":HOST,
            "session":input["session"], "seq":7, "enabled":false})
        )
    );
    for token in ["expired", "revoked", "stale", "other", "missing"] {
        let (status, error) = request(&input, Some(HOST), "POST", token);
        assert_eq!(status, 403, "{token}");
        assert_eq!(error["error"]["code"], DENIED);
    }
    assert_eq!(request(&input, None, "POST", "valid").0, 403);
    assert_eq!(request(&input, Some(HOST), "GET", "valid").0, 403);
    input["loomId"] = json!("wrong-loom");
    assert_eq!(request(&input, Some(HOST), "POST", "valid").0, 403);
}
