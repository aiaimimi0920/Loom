#[test]
#[ignore = "explicit local loopback TLS with independently built Otter native receiver test EXE"]
fn otter_watermark_native_joint_real_https() {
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
    let a_key = ed25519_dalek::SigningKey::from_bytes(&loom_security::os_random_bytes());
    let b_key = ed25519_dalek::SigningKey::from_bytes(&loom_security::os_random_bytes());
    let (a, _) = wall_http::pair_with_key(f.port, "Same Otter", &a_key);
    let (b, _) = wall_http::pair_with_key(f.port, "Same Otter", &b_key);
    let spawn = |id: &str,
                 key: &ed25519_dalek::SigningKey,
                 name: &str,
                 profile: &PathBuf,
                 rounds: usize| {
        let phases = f.root.join(name);
        fs::create_dir(&phases).unwrap();
        let mut child = Receiver(
            Command::new(&exe)
                .args([
                    "live_relay_http::watermark::tests::loom_watermark_receiver_joint",
                    "--exact",
                    "--ignored",
                    "--test-threads=1",
                    "--nocapture",
                ])
                .stdin(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut pipe = child.0.stdin.take().unwrap();
        serde_json::to_writer(&mut pipe, &json!({
            "origin":format!("https://127.0.0.1:{port}"),"certificate":info["certificate"],
            "loomId":info["loomId"], "receiver":name, "rounds":rounds,
            "identity":{"schemaVersion":1,"deviceId":id,"privateKey":BASE64.encode(key.to_bytes()),
              "publicKey":BASE64.encode(key.verifying_key().to_bytes())},
            "profile":profile, "phases":phases
        })).unwrap();
        drop(pipe);
        (phases, child)
    };
    let step = |phases: &PathBuf, child: &mut Receiver, i| {
        fs::write(phases.join(format!("run-{i}")), b"go").unwrap();
        let done = phases.join(format!("done-{i}"));
        let end = Instant::now() + Duration::from_secs(10);
        while !done.exists() {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "Otter exited before round {i}"
            );
            assert!(Instant::now() < end, "Otter round {i} timed out");
            thread::sleep(Duration::from_millis(10));
        }
    };
    let read =
        |id: &str| wall_http::admin(f.port, "GET", &format!("/v1/devices/{id}/watermark"), None).1;
    let apply = |req: &str, view: &Value, pattern: &str| {
        wall_http::admin(
            f.port,
            "POST",
            &format!("/v1/devices/{b}/watermark-requests"),
            Some(
                json!({"requestId":req,"receiverGeneration":view["receiverGeneration"],
                "expectedRevision":view["snapshot"]["revision"],"mark":watermark_mark(pattern)}),
            ),
        )
    };
    let ap = f.root.join("profile-a");
    let bp = f.root.join("profile-b");
    let (a_phase, mut a_child) = spawn(&a, &a_key, "receiver-a", &ap, 2);
    let (b_phase, mut b_child) = spawn(&b, &b_key, "receiver-b", &bp, 7);
    step(&a_phase, &mut a_child, 0);
    step(&b_phase, &mut b_child, 0);
    let av = read(&a);
    let bv = read(&b);
    assert_eq!(av["state"], "ready");
    assert_eq!(bv["state"], "ready");
    assert_eq!(av["snapshot"]["mark"], bv["snapshot"]["mark"]);
    assert_ne!(av["snapshot"]["revision"], bv["snapshot"]["revision"]);
    assert_eq!(apply("wrong-target", &av, "B only {width}").0, 409);
    assert_eq!(apply("target-b", &bv, "B only {width}").0, 202);
    step(&a_phase, &mut a_child, 1);
    step(&b_phase, &mut b_child, 1);
    assert_eq!(read(&b)["receipts"][0]["status"], "pending");
    step(&b_phase, &mut b_child, 2);
    let saved = read(&b);
    assert_eq!(saved["receipts"][0]["status"], "applied");
    assert_eq!(saved["snapshot"]["mark"], watermark_mark("B only {width}"));
    let b_file = bp.join("static-export-policy.json");
    let mut local: Value = serde_json::from_slice(&fs::read(&b_file).unwrap()).unwrap();
    assert_eq!(local["template"]["pattern"], "B only {width}");
    assert_eq!(read(&a)["snapshot"], av["snapshot"]);
    assert!(!ap.join("static-export-policy.json").exists());
    assert_eq!(apply("stale", &bv, "stale").0, 409);
    assert_eq!(apply("racing", &saved, "would overwrite").0, 202);
    local["template"]["pattern"] = json!("local editor won");
    fs::write(&b_file, serde_json::to_vec(&local).unwrap()).unwrap();
    step(&b_phase, &mut b_child, 3);
    step(&b_phase, &mut b_child, 4);
    let after_conflict = read(&b);
    assert_eq!(after_conflict["receipts"][1]["status"], "conflict");
    assert_eq!(
        after_conflict["snapshot"]["mark"]["pattern"],
        "local editor won"
    );
    let persistent_mark = "B survives restart {width}";
    assert_eq!(apply("persist-b", &after_conflict, persistent_mark).0, 202);
    step(&b_phase, &mut b_child, 5);
    step(&b_phase, &mut b_child, 6);
    let before_restart = read(&b);
    assert_eq!(before_restart["receipts"][2]["status"], "applied");
    assert_eq!(
        before_restart["snapshot"]["mark"],
        watermark_mark(persistent_mark)
    );
    assert!(a_child.0.wait().unwrap().success());
    assert!(b_child.0.wait().unwrap().success());
    f.devices.lock().unwrap().revoke_device_sessions(&b);
    assert_eq!(read(&b)["state"], "offline");
    assert_eq!(apply("offline", &saved, "no queue").0, 409);
    let (restart, mut restarted) = spawn(&b, &b_key, "receiver-restart", &bp, 1);
    step(&restart, &mut restarted, 0);
    let reopened = read(&b);
    assert_eq!(
        reopened["snapshot"]["mark"],
        before_restart["snapshot"]["mark"]
    );
    assert_ne!(
        reopened["snapshot"]["revision"],
        before_restart["snapshot"]["revision"]
    );
    assert_ne!(
        reopened["receiverGeneration"],
        before_restart["receiverGeneration"]
    );
    assert_eq!(reopened["receipts"], json!([]));
    assert!(restarted.0.wait().unwrap().success());
}
