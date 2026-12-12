#[test]
#[ignore = "explicit local loopback TLS with independently built Otter native receiver test EXE"]
fn otter_pin_interaction_native_joint_real_https() {
    pin_interaction_receivers(false);
}

#[test]
#[ignore = "independent native devices with late receipts and per-device restart"]
fn otter_two_pin_receivers_late_receipt_and_restart() {
    pin_interaction_receivers(true);
}

fn pin_interaction_receivers(dual: bool) {
    use std::process::{Child, Command, Stdio};
    struct Receiver(Child);
    impl Drop for Receiver {
        fn drop(&mut self) {
            if !matches!(self.0.try_wait(), Ok(Some(_))) {
                let _ = self.0.kill();
            }
            let _ = self.0.wait();
        }
    }
    let exe = PathBuf::from(std::env::var_os("OTTER_NATIVE_TEST_EXE").unwrap());
    assert!(exe.is_absolute() && exe.is_file());
    let f = Fixture::new();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    assert_eq!(
        wall_http::admin(
            f.port,
            "PUT",
            "/v1/otter/connections/lan",
            Some(json!({"enabled":true,"host":"127.0.0.1","port":port}))
        )
        .0,
        200
    );
    let info = wall_http::public(f.port, "GET", "/v1/otter/identity", None).1;
    let key = ed25519_dalek::SigningKey::from_bytes(&loom_security::os_random_bytes());
    let (device, _) = wall_http::pair_with_key(f.port, "Joint pin receiver", &key);
    let other_key = ed25519_dalek::SigningKey::from_bytes(&loom_security::os_random_bytes());
    let (other, _) = wall_http::pair_with_key(f.port, "Other receiver", &other_key);
    let path = format!("/api/v1/otter/devices/{device}/pin-interaction");
    let profile = f.root.join("app-settings.json");
    let peer_profile = f.root.join("peer-settings.json");
    for path in [&profile, &peer_profile] {
        fs::write(path, br#"{"schemaVersion":2,"foreign":{"keep":true}}"#).unwrap();
    }

    let spawn = |receiver: &str, rounds: usize| {
        let phases = f.root.join(receiver);
        fs::create_dir(&phases).unwrap();
        let peer = receiver.starts_with("peer-");
        let (mut command, device, key, profile) = if peer {
            (
                crate::tests::joint_receiver(&exe),
                &other,
                &other_key,
                &peer_profile,
            )
        } else {
            (Command::new(&exe), &device, &key, &profile)
        };
        let mut child = Receiver(command
            .args(["desktop::application::pin_interaction_joint::loom_pin_interaction_receiver_joint",
                "--exact", "--ignored", "--test-threads=1", "--nocapture"])
            .stdin(Stdio::piped()).spawn().unwrap());
        let mut pipe = child.0.stdin.take().unwrap();
        serde_json::to_writer(&mut pipe, &json!({
            "origin":format!("https://127.0.0.1:{port}"),"certificate":info["certificate"],
            "loomId":info["loomId"], "receiver":receiver, "rounds":rounds,
            "identity":{"schemaVersion":1,"deviceId":device,"privateKey":BASE64.encode(key.to_bytes()),
              "publicKey":BASE64.encode(key.verifying_key().to_bytes())},
            "profile":profile, "phases":phases
        })).unwrap();
        drop(pipe);
        (phases, child)
    };
    let step = |phases: &PathBuf, child: &mut Receiver, i| {
        fs::write(phases.join(format!("run-{i}")), b"go").unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !phases.join(format!("done-{i}")).exists() {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "Otter exited before round {i}"
            );
            assert!(Instant::now() < deadline, "Otter round {i} timed out");
            thread::sleep(Duration::from_millis(10));
        }
    };
    let read = || wall_http::admin(f.port, "GET", &path, None).1;
    let peer_read = || {
        wall_http::admin(
            f.port,
            "GET",
            &format!("/api/v1/otter/devices/{other}/pin-interaction"),
            None,
        )
        .1
    };
    let choose = |target: &str, generation: &Value, revision: u64| {
        let generation = generation.as_str().unwrap();
        wall_http::admin(
            f.port,
            "PUT",
            &format!(
                "/api/v1/otter/devices/{target}/pin-interaction?receiverGeneration={generation}"
            ),
            Some(json!({"expectedRevision":revision,"policy":{
                "doubleClickAction":if target == other {"toggle-actual-size"} else {"copy-and-close"},
                "forceRedaction":target != other
            }})),
        )
    };
    let (phases, mut child) = spawn("pin-receiver-initial", 3);
    step(&phases, &mut child, 0);
    let initial = read();
    assert_eq!(initial["online"], true);
    assert_eq!(initial["policy"]["doubleClickAction"], "minify");
    assert_eq!(initial["policy"]["forceRedaction"], false);
    let generation = &initial["receiverGeneration"];
    let mut second = dual.then(|| spawn("peer-initial", 3));
    if let Some((phases, peer)) = &mut second {
        step(phases, peer, 0);
        assert_eq!(peer_read()["policy"]["doubleClickAction"], "minify");
    }
    assert_eq!(choose(&other, generation, 0).0, 409);
    let (code, queued) = choose(&device, generation, 0);
    assert_eq!(code, 202);
    let id = queued["pendingRequestId"].as_str().unwrap();
    step(&phases, &mut child, 1);
    assert_eq!(read()["revision"], 0, "Loom advanced before the receipt");
    assert_eq!(read()["policy"]["forceRedaction"], false);
    let disk: Value = serde_json::from_slice(&fs::read(&profile).unwrap()).unwrap();
    assert_eq!(disk["pinInteraction"]["revision"], 1);
    assert_eq!(disk["pinInteraction"]["policy"]["forceRedaction"], true);
    assert_eq!(
        disk["pinInteraction"]["policy"]["doubleClickAction"],
        "copy-and-close"
    );
    assert_eq!(disk["foreign"], json!({"keep":true}));
    let mut peer_generation = Value::Null;
    if let Some((phases, peer)) = &mut second {
        let before = peer_read();
        assert_eq!(before["revision"], 0);
        assert!(before["pendingRequestId"].is_null());
        peer_generation = before["receiverGeneration"].clone();
        let (status, pending) = choose(&other, &peer_generation, 0);
        assert_eq!(status, 202);
        assert_ne!(pending["pendingRequestId"], id);
        step(phases, peer, 1);
        step(phases, peer, 2);
        assert!(peer.0.wait().unwrap().success());
        let peer = peer_read();
        assert_eq!(peer["revision"], 1);
        assert_eq!(peer["policy"]["doubleClickAction"], "toggle-actual-size");
        assert_eq!(peer["policy"]["forceRedaction"], false);
        assert_eq!(
            peer["lastReceipt"]["requestId"],
            pending["pendingRequestId"]
        );
        assert_eq!(peer["lastReceipt"]["status"], "applied");
        assert_eq!(read()["pendingRequestId"], id);
        assert_eq!(read()["revision"], 0);
    }
    step(&phases, &mut child, 2);
    let applied = read();
    assert_eq!(applied["lastReceipt"]["requestId"], id);
    assert_eq!(applied["lastReceipt"]["status"], "applied");
    assert_eq!(applied["pendingRequestId"], Value::Null);
    assert_eq!(applied["revision"], 1);
    assert_eq!(applied["policy"]["forceRedaction"], true);
    assert!(child.0.wait().unwrap().success());

    let (restart, mut restarted) = spawn("pin-receiver-restart", 1);
    step(&restart, &mut restarted, 0);
    let reopened = read();
    assert_eq!(reopened["revision"], applied["revision"]);
    assert_eq!(reopened["policy"], applied["policy"]);
    assert_ne!(reopened["receiverGeneration"], *generation);
    assert_eq!(choose(&device, generation, 1).0, 409);
    assert!(restarted.0.wait().unwrap().success());
    if dual {
        // The first receiver's delayed acknowledgement must not overwrite the second.
        let before = peer_read();
        assert_eq!(before["policy"]["doubleClickAction"], "toggle-actual-size");
        assert_eq!(before["policy"]["forceRedaction"], false);
        let (phases, mut peer) = spawn("peer-restart", 1);
        step(&phases, &mut peer, 0);
        assert!(peer.0.wait().unwrap().success());
        let peer = peer_read();
        assert_eq!(peer["policy"], before["policy"]);
        assert_eq!(peer["revision"], 1);
        assert_ne!(peer["receiverGeneration"], peer_generation);
        assert_eq!(choose(&other, &peer_generation, 1).0, 409);
        assert_eq!(read()["policy"], applied["policy"]);
    }
}
