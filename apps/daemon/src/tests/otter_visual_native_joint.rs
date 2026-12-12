// The child produces the image and verifies real receipts. It never receives an MCP read token.
#[test]
#[ignore = "explicit Otter native test EXE and isolated localhost HTTP/HTTPS"]
fn otter_visual_native_joint_loopback() {
    visual_context_joint(false);
}

#[test]
#[ignore = "paired Otter sender on a second Windows machine; no admin or MCP token"]
fn otter_visual_paired_sender_only() {
    assert!(std::env::var_os("OTTER_JOINT_RECEIVER_LAUNCHER").is_some());
    visual_context_joint(true);
}

fn visual_context_joint(peer: bool) {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    use std::process::{Child, Command, Stdio};

    struct Sender(Child);
    impl Drop for Sender {
        fn drop(&mut self) {
            if !matches!(self.0.try_wait(), Ok(Some(_))) {
                let _ = self.0.kill();
            }
            let _ = self.0.wait();
        }
    }

    let exe = PathBuf::from(std::env::var_os("OTTER_NATIVE_TEST_EXE").expect("Otter test EXE"));
    assert!(exe.is_absolute() && exe.is_file());
    let f = Fixture::new();
    let remote = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let lan = json!({"enabled":true, "host":"127.0.0.1", "port":remote});
    assert_eq!(
        wall_http::admin(f.port, "PUT", "/v1/otter/connections/lan", Some(lan)).0,
        200
    );
    let info = wall_http::public(f.port, "GET", "/v1/otter/identity", None).1;
    let key = ed25519_dalek::SigningKey::from_bytes(&loom_security::os_random_bytes());
    let (device, _) = wall_http::pair_with_key(f.port, "Visual sender fixture", &key);
    let mut command = if peer {
        crate::tests::joint_receiver(&exe)
    } else {
        Command::new(exe)
    };
    let mut sender = Sender(
        command
            .current_dir(&f.root)
            .args([
                "desktop::loom_mcp_push_entry::tests::loom_visual_sender_joint",
                "--exact",
                "--ignored",
                "--test-threads=1",
                "--nocapture",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut input = json!({
        "remotePort":remote, "certificate":info["certificate"],
        "loomId":info["loomId"],
        "identity":{"schemaVersion":1,"deviceId":device,"privateKey":BASE64.encode(key.to_bytes()),
            "publicKey":BASE64.encode(key.verifying_key().to_bytes())}
    });
    if !peer {
        input["localPort"] = json!(f.port);
        input["token"] = json!(test_bound_daemon_token(f.port).unwrap());
    }
    serde_json::to_writer(sender.0.stdin.take().unwrap(), &input).unwrap();
    let deadline = Instant::now() + Duration::from_secs(35);
    loop {
        if let Some(status) = sender.0.try_wait().unwrap() {
            assert!(status.success(), "Otter sender failed");
            break;
        }
        assert!(Instant::now() < deadline, "Otter sender timed out");
        thread::sleep(Duration::from_millis(20));
    }
    let mut output = String::new();
    sender
        .0
        .stdout
        .take()
        .unwrap()
        .take(4096)
        .read_to_string(&mut output)
        .unwrap();
    let evidence: Value = serde_json::from_str(
        output
            .lines()
            .find_map(|line| line.split_once("OTTER_MCP_JOINT=").map(|(_, data)| data))
            .expect("Otter did not verify both receipts"),
    )
    .unwrap();

    let issue = |scope| {
        let (status, body) = wall_http::admin(
            f.port,
            "POST",
            "/v1/mcp-share/tokens",
            Some(json!({"label":scope, "scopes":[scope]})),
        );
        assert_eq!(status, 201);
        body["token"].as_str().unwrap().to_owned()
    };
    let screen = issue("screen:read");
    let reader = issue("otter:visual-context:read");
    let call = |token: &str, name: &str, arguments: Value| {
        let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}})
        .to_string();
        let (status, response) = wall_http::response(http_request_with_bearer(
            f.port,
            "POST",
            "/mcp",
            Some(&body),
            token,
        ));
        assert_eq!(status, 200);
        response
    };
    let list = || {
        call(&reader, "otter_list_visual_contexts", json!({}))["result"]["structuredContent"]
            ["contexts"]
            .as_array()
            .unwrap()
            .clone()
    };
    let routes: &[&str] = if peer {
        &["remote"]
    } else {
        &["local", "remote"]
    };
    assert_eq!(list().len(), routes.len());
    for &route in routes {
        let handle = evidence[route].as_str().unwrap();
        assert_eq!(handle.strip_prefix("@otter:ctx_").unwrap().len(), 32);
        let read = |token: &str| call(token, "otter_get_visual_context", json!({"handle":handle}));
        assert_eq!(read(&screen)["error"]["code"], -32003);
        let note = format!("{route} fixture");
        assert!(list()
            .iter()
            .any(|entry| entry["handle"] == handle && entry["intentNote"] == note));
        let gate = std::sync::Barrier::new(2);
        let consume = || {
            gate.wait();
            read(&reader)
        };
        let mut results = thread::scope(|scope| {
            let other = scope.spawn(consume);
            [consume(), other.join().unwrap()]
        });
        results.sort_by_key(|item| item.get("error").is_some());
        assert_eq!(results[1]["error"]["code"], -32004);
        let content = &results[0]["result"]["content"];
        assert_eq!(content[0]["mimeType"], "image/png");
        assert_eq!(content[1]["text"], format!("64 × 64\n{note}"));
        let bytes = BASE64.decode(content[0]["data"].as_str().unwrap()).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), evidence["digest"]);
        let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (64, 64));
        assert_eq!(image.get_pixel(32, 32).0, [0, 0, 0, 255]);
        assert!(!image.pixels().any(|pixel| pixel.0 == [0, 255, 17, 255]));
    }
    assert!(list().is_empty());
}
