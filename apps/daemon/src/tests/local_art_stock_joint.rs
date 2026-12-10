// Real Loom HTTPS and read-only public market request from Otter's signed QuickJS worker.
#[test]
#[ignore = "requires the trial stock bundles, an explicit Otter test executable, and public quote access"]
fn official_stock_joint_runs_in_otter_quickjs() {
    use std::fs::OpenOptions;

    let sustain = std::env::var_os("LOOM_STOCK_TRIAL_SUSTAIN").is_some_and(|value| {
        assert_eq!(value, "1", "set LOOM_STOCK_TRIAL_SUSTAIN=1 or leave unset");
        true
    });
    let reconnect = std::env::var_os("LOOM_STOCK_TRIAL_RECONNECT").is_some_and(|value| {
        assert_eq!(
            value, "1",
            "set LOOM_STOCK_TRIAL_RECONNECT=1 or leave unset"
        );
        true
    });
    let exe = PathBuf::from(std::env::var_os("OTTER_NATIVE_TEST_EXE").expect("explicit test EXE"))
        .canonicalize()
        .unwrap();
    assert!(exe.to_string_lossy().starts_with(r"\\?\C:\"));
    let (mut f, mut evidence) = stock_trial_fixture();
    let reservation = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let tls = reservation.local_addr().unwrap().port();
    drop(reservation);
    let set_lan = |enabled| {
        let (status, lan) = admin(
            f.port,
            "PUT",
            "/v1/otter/connections/lan",
            Some(json!({"enabled":enabled,"host":"127.0.0.1","port":tls})),
        );
        assert_eq!(status, 200, "{lan}");
        assert_eq!(lan["listening"], enabled);
        lan["endpoint"].clone()
    };
    let endpoint = set_lan(true);
    f.request["binding"]["origin"] = endpoint.clone();
    let (status, identity) = admin(f.port, "GET", "/v1/otter/identity", None);
    assert_eq!(status, 200);
    assert_eq!(identity["endpoint"], endpoint);
    stock_trial_consent(&f, "allow", 0);

    let input = f.root.join("stock-joint-input.json");
    // The test can retain failure evidence, but its ephemeral device private key is not evidence.
    struct DropInput(PathBuf);
    impl Drop for DropInput {
        fn drop(&mut self) {
            if self.0.exists() {
                let _ = fs::remove_file(&self.0);
            }
        }
    }
    let descriptor = json!({
        "stockTrial": true, "stockSustain": sustain, "stockReconnect": reconnect,
        "request": f.request, "issuer": f.issuer,
        "certificate":identity["certificate"], "identity": {
            "schemaVersion":1,"deviceId":f.device,"privateKey":BASE64.encode(f.key.to_bytes()),
            "publicKey":BASE64.encode(f.key.verifying_key().to_bytes())
        }
    });
    let output = |name| {
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(f.root.join(name))
            .unwrap()
    };
    let mut file = output("stock-joint-input.json");
    let input_guard = DropInput(input.clone());
    file.write_all(&serde_json::to_vec(&descriptor).unwrap())
        .unwrap();
    drop(file);
    let mut child = joint::Otter(Command::new(&exe)
        .args(["device_session_client::tests::live_control::art_prepare::joint::art_service_joint_real_loom", "--exact", "--ignored", "--test-threads=1", "--nocapture"])
        .env("OTTER_LOCAL_ART_JOINT_INPUT", &input)
        .stdout(output("stock-otter.stdout.log"))
        .stderr(output("stock-otter.stderr.log"))
        .spawn().unwrap());
    let quote = wait_for_stock_marker(&mut child, &f.root, "stock-quote-ready.json", 85);
    assert_stock_quote(&quote);
    let cache: Value =
        serde_json::from_slice(&fs::read(f.root.join("otter-joint-cache.json")).unwrap()).unwrap();
    assert_eq!(cache["sourceDigest"], evidence["sourceDigest"]);
    if sustain {
        let sustained =
            wait_for_stock_marker(&mut child, &f.root, "stock-quote-sustained.json", 405);
        assert_stock_quote(&sustained["quote"]);
        assert!(sustained["quoteCount"].as_u64().unwrap() >= 3);
        assert!(sustained["elapsedMs"].as_u64().unwrap() > 300_000);
        assert!(
            sustained["postExpirySubmitAtMs"].as_u64().unwrap()
                >= sustained["originalExpiresAtMs"].as_u64().unwrap()
        );
        assert_eq!(sustained["renewedInSameRuntime"], true);
        evidence["sustained"] = sustained;
    }
    if reconnect {
        set_lan(false);
        assert!(std::net::TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], tls)),
            Duration::from_secs(2),
        )
        .is_err());
        output("stock-link-down");
        let down = wait_for_stock_marker(&mut child, &f.root, "stock-link-observed.json", 75);
        assert_eq!(down["published"], false);
        // Invalidate Device sessions through the real management route without changing
        // this paired device's key or its Art approval. This is separate from loss of TCP.
        rotate_stock_trial_device(&f);
        assert_eq!(set_lan(true), endpoint);
        output("stock-link-restored");
        let fresh = wait_for_stock_marker(&mut child, &f.root, "stock-reconnected.json", 100);
        assert_stock_quote(&fresh["quote"]);
        assert_eq!(fresh["oldSessionRejected"], true);
        assert_eq!(fresh["distinctDeviceSession"], true);
        assert_eq!(fresh["freshExecutionGrant"], true);
        assert_eq!(fresh["newInstance"], true);
        evidence["reconnected"] = fresh;
    }
    stock_trial_consent(&f, "revoke", 1);
    output("otter-joint-revoked");
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            assert!(
                status.success(),
                "Otter failed after revocation; {}",
                f.root.display()
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Otter did not exit; {}",
            f.root.display()
        );
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(
        fs::read(f.root.join("otter-joint-complete")).unwrap(),
        b"revocation-rejected"
    );
    drop(input_guard);
    let retired =
        loom_tool_registry::framework_process::invalidate_persistent_mcp_framework_hosts();
    assert!(retired.drained);
    evidence["quote"] = quote;
    evidence["revoked"] = json!(true);
    println!("OFFICIAL_STOCK_OTTER_JOINT {evidence}");
}

fn wait_for_stock_marker(
    child: &mut joint::Otter,
    root: &std::path::Path,
    marker: &str,
    seconds: u64,
) -> Value {
    let path = root.join(marker);
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match fs::read(&path) {
            Ok(bytes) => return serde_json::from_slice(&bytes).unwrap(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => panic!("{}: {error}", path.display()),
        }
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "Otter exited before {}",
            path.display()
        );
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {}",
            path.display()
        );
        thread::sleep(Duration::from_millis(250));
    }
}

fn assert_stock_quote(quote: &Value) {
    assert_eq!(quote["code"], "SZ000034");
    assert!(quote["price"].as_f64().is_some_and(|price| price > 0.0));
    assert_eq!(quote["rendered"], true);
}
