#[test]
#[ignore = "explicit local loopback TLS with independently built Otter native receiver test EXE"]
fn otter_pin_interaction_native_joint_real_https() {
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
    let (other, _) = wall_http::pair(f.port, "Unrelated receiver");
    let path = format!("/api/v1/otter/devices/{device}/pin-interaction");
    let profile = f.root.join("app-settings.json");
    fs::write(&profile, br#"{"schemaVersion":2,"foreign":{"keep":true}}"#).unwrap();

    let spawn = |receiver: &str, rounds: usize| {
        let phases = f.root.join(receiver);
        fs::create_dir(&phases).unwrap();
        let mut child = Receiver(Command::new(&exe)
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
    let choose = |target: &str, generation: &Value, revision: u64| {
        let generation = generation.as_str().unwrap();
        wall_http::admin(
            f.port,
            "PUT",
            &format!(
                "/api/v1/otter/devices/{target}/pin-interaction?receiverGeneration={generation}"
            ),
            Some(
                json!({"expectedRevision":revision,"policy":{"doubleClickAction":"copy-and-close"}}),
            ),
        )
    };
    let (phases, mut child) = spawn("pin-receiver-initial", 3);
    step(&phases, &mut child, 0);
    let initial = read();
    assert_eq!(initial["online"], true);
    assert_eq!(initial["policy"]["doubleClickAction"], "minify");
    let generation = &initial["receiverGeneration"];
    assert_eq!(choose(&other, generation, 0).0, 409);
    let (code, queued) = choose(&device, generation, 0);
    assert_eq!(code, 202);
    let id = queued["pendingRequestId"].as_str().unwrap();
    step(&phases, &mut child, 1);
    assert_eq!(read()["revision"], 0, "Loom advanced before the receipt");
    let disk: Value = serde_json::from_slice(&fs::read(&profile).unwrap()).unwrap();
    assert_eq!(disk["pinInteraction"]["revision"], 1);
    assert_eq!(
        disk["pinInteraction"]["policy"]["doubleClickAction"],
        "copy-and-close"
    );
    assert_eq!(disk["foreign"], json!({"keep":true}));
    step(&phases, &mut child, 2);
    let applied = read();
    assert_eq!(applied["lastReceipt"]["requestId"], id);
    assert_eq!(applied["lastReceipt"]["status"], "applied");
    assert_eq!(applied["pendingRequestId"], Value::Null);
    assert_eq!(applied["revision"], 1);
    assert!(child.0.wait().unwrap().success());

    let (restart, mut restarted) = spawn("pin-receiver-restart", 1);
    step(&restart, &mut restarted, 0);
    let reopened = read();
    assert_eq!(reopened["revision"], applied["revision"]);
    assert_eq!(reopened["policy"], applied["policy"]);
    assert_ne!(reopened["receiverGeneration"], *generation);
    assert_eq!(choose(&device, generation, 1).0, 409);
    assert!(restarted.0.wait().unwrap().success());
}
