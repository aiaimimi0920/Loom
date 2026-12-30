use super::*;

#[test]
fn cloud_actions_have_bounded_network_budget_without_extending_local_routes() {
    assert_eq!(
        daemon_action_timeout("/v1/ai/images/models"),
        Duration::from_secs(20)
    );
    for path in [
        "/v1/naccount/refresh",
        "/v1/naccount/logout",
        "/v1/orch-uplink/connect",
        "/v1/orch-uplink/otter-compute",
        "/v1/asset-library/library",
        "/v1/asset-library/resources",
    ] {
        assert_eq!(daemon_action_timeout(path), Duration::from_secs(90));
    }
    assert_eq!(
        daemon_action_timeout("/v1/asset-library/download"),
        Duration::from_secs(120)
    );
    assert_eq!(
        daemon_action_timeout("/v1/asset-library/install"),
        Duration::from_secs(120)
    );
    for path in [
        "/v1/frameworks/install",
        "/v1/frameworks/process/install",
        "/v1/frameworks/neuro.official%2Fworkflow/install",
    ] {
        assert_eq!(daemon_action_timeout(path), Duration::from_secs(60));
    }
    for path in [
        "/v1/workflows",
        "/v1/ai/images/config",
        "/v1/ai/images/models/other",
        "/v1/frameworks",
        "/v1/frameworks/process/uninstall",
        "/v1/frameworks/process/unknown/install",
        "/v1/asset-library/download/other",
        "/v1/asset-library/install/other",
        "/v1/naccount/unknown",
        "/v1/orch-uplink/disconnect",
        "/v1/orch-uplink/compute-enable",
        "/v1/orch-uplink/compute-status",
        "/v1/orch-uplink/otter-compute/other",
    ] {
        assert_eq!(
            daemon_action_timeout(path),
            LOOM_DAEMON_DEFAULT_REQUEST_TIMEOUT
        );
    }
}

#[test]
fn otter_compute_accepts_exact_local_requests_only() {
    let _guard = ENV_LOCK.lock().unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let _origin = TestDaemonOrigin::bind(&listener);
    let url = format!("http://{}", listener.local_addr().unwrap());
    let path = "/v1/orch-uplink/otter-compute";
    assert_eq!(
        daemon_get_timeout(path),
        LOOM_DAEMON_DEFAULT_REQUEST_TIMEOUT
    );
    let body = serde_json::json!({"action":"enable", "deviceIds":["device-a", "device-b"]});
    let server = listener.try_clone().unwrap();
    let requests = thread::spawn(move || {
        ["GET", "POST"].map(|method| {
            let (mut stream, _) = server.accept().unwrap();
            let request = read_test_http_request(&mut stream);
            write_test_json_response(
                &mut stream,
                "200 OK",
                r#"{"devices":[],"packageConfigured":true}"#,
            );
            assert!(request.starts_with(&format!("{method} {path} HTTP/1.1\r\n")));
            request
        })
    });
    http_get_json(&url, path).unwrap();
    http_post_json(&url, path, &body).unwrap();
    let [_, post] = requests.join().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(post.split_once("\r\n\r\n").unwrap().1).unwrap(),
        body
    );

    listener.set_nonblocking(true).unwrap();
    assert!(http_get_binary(&url, path).is_err());
    assert!(http_delete_json(&url, path, None).is_err());
    assert!(http_post_json(&url, &format!("{path}?other"), &body).is_err());
    connection_store()
        .save_update(
            loom_local_data::LoomConnectionUpdate {
                mode: loom_local_data::ConnectionMode::Remote,
                remote_url: Some(url.clone()),
                ..Default::default()
            },
            &url,
        )
        .unwrap();
    assert!(http_get_json(&url, path).is_err());
    assert!(http_post_json(&url, path, &body).is_err());
    assert!(
        matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn refresh_response_after_local_budget_succeeds_only_with_cloud_budget() {
    let _guard = ENV_LOCK.lock().expect("env lock");
    // Simulate a refresh exceeding the three-second local budget without connecting to the account service or using a real refresh token.
    for old_budget in [true, false] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind refresh fixture");
        let _origin = TestDaemonOrigin::bind(&listener);
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept refresh fixture");
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let request = read_test_http_request(&mut stream);
            assert!(request.starts_with("POST /v1/naccount/refresh HTTP/1.1\r\n"));
            thread::sleep(LOOM_DAEMON_DEFAULT_REQUEST_TIMEOUT + Duration::from_secs(1));
            let body = r#"{"status":"signed_in","principal":"fixture","name":"fixture"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            // The legacy budget disconnects first, so a write failure is expected; the thread always finishes cleanly.
            let _ = stream.write_all(response.as_bytes());
        });
        let url = format!("http://{address}");
        let body = serde_json::json!({});
        let result = if old_budget {
            http_request_json_with_timeout(
                &url,
                "POST",
                "/v1/naccount/refresh",
                Some(&body),
                LOOM_DAEMON_DEFAULT_REQUEST_TIMEOUT,
            )
        } else {
            http_post_json(&url, "/v1/naccount/refresh", &body)
        };
        server.join().expect("join refresh fixture");
        if old_budget {
            assert!(
                result.is_err(),
                "legacy three-second budget must reproduce failure"
            );
        } else {
            assert_eq!(
                result.expect("cloud action should wait for actual response")["status"],
                "signed_in"
            );
        }
    }
}
