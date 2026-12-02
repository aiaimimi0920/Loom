// Loom daemon tests fragment 9; included into the shared crate test module.
#[test]
fn concurrency_fixture_requests_shutdown_before_joining_clients() {
    let (shutdown_tx, shutdown_rx) = mpsc::channel();
    let (client_release_tx, client_release_rx) = mpsc::channel();
    let server = thread::spawn(move || -> Result<()> {
        shutdown_rx
            .recv_timeout(Duration::from_secs(3))
            .context("wait fixture shutdown")?;
        let _ = client_release_tx.send(());
        Ok(())
    });
    let mut fixture = ConcurrencyTestFixture::new(shutdown_tx, server);
    let client_result_rx = fixture.spawn_client(move || {
        client_release_rx
            .recv_timeout(Duration::from_secs(2))
            .is_ok()
    });

    let (finish_tx, finish_rx) = mpsc::channel();
    let finish_thread = thread::spawn(move || {
        let _ = finish_tx.send(fixture.finish());
    });
    let early_result = finish_rx.recv_timeout(Duration::from_millis(750));
    let completed_before_client_timeout = early_result.is_ok();
    let finish_result = early_result.unwrap_or_else(|_| {
        finish_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("fixture finish after client timeout")
    });
    let client_unblocked_by_shutdown = client_result_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("fixture client result");
    finish_thread.join().expect("fixture finish thread");

    finish_result.expect("finish fixture");
    assert!(
        completed_before_client_timeout,
        "fixture joined clients before requesting daemon shutdown"
    );
    assert!(
        client_unblocked_by_shutdown,
        "daemon shutdown did not unblock the fixture client"
    );
}

fn canonical_test_path(path: impl AsRef<Path>) -> PathBuf {
    fs::canonicalize(path).expect("canonicalize test path")
}

fn run_otter_bridge_text(runtime: &DaemonRuntime, request: &str) -> serde_json::Value {
    let workflow_root = runtime
        .hook_bridge
        .lock()
        .expect("lock hook bridge runtime for test")
        .workflow_root
        .clone();
    let result = handle_otter_bridge_websocket_text(
        request,
        &runtime.mcp_servers,
        &runtime.tool_registry,
        &runtime.workflow_store,
        &runtime.settings,
        &runtime.shared_images,
        &runtime.framework_registry,
        &runtime.control_plane_root,
        &workflow_root,
        &runtime.run_store,
    );
    serde_json::from_str(&result.response).expect("hook bridge json response")
}

fn run_otter_bridge_text_with_intermediate(
    runtime: &DaemonRuntime,
    request: &str,
) -> (Vec<serde_json::Value>, serde_json::Value) {
    let workflow_root = runtime
        .hook_bridge
        .lock()
        .expect("lock hook bridge runtime for test")
        .workflow_root
        .clone();
    let mut intermediate = Vec::new();
    let result = handle_otter_bridge_websocket_text_with_intermediate(
        request,
        &runtime.mcp_servers,
        &runtime.tool_registry,
        &runtime.workflow_store,
        &runtime.settings,
        &runtime.shared_images,
        &runtime.framework_registry,
        &runtime.control_plane_root,
        &workflow_root,
        &runtime.run_store,
        Some(&runtime.surface_actions),
        &mut |message| {
            intermediate
                .push(serde_json::from_str(&message).expect("intermediate hook bridge json"));
        },
    );
    (
        intermediate,
        serde_json::from_str(&result.response).expect("hook bridge json response"),
    )
}

fn read_otter_terminal_response(
    socket: &mut loom_local_channel::ClientSocket,
    request_id: &str,
) -> Value {
    loop {
        let message = read_otter_bridge_json(socket);
        if message["requestId"] == request_id
            && message.get("status").is_some()
            && message.get("method").is_none()
        {
            return message;
        }
    }
}

fn formal_art_execute_request(
    request_id: &str,
    node_id: &str,
    art_id: &str,
    input: Option<Value>,
    parameters: Value,
) -> String {
    let mut inputs = serde_json::Map::new();
    if let Some(input) = input {
        inputs.insert("input".to_owned(), input);
    }
    json!({
        "method": loom_protocol::HOOK_METHOD_ART_EXECUTE,
        "params": {
            "protocolVersion": loom_protocol::HOOK_PROTOCOL_VERSION,
            "requestId": request_id,
            "nodeId": node_id,
            "artId": art_id,
            "generation": 1,
            "outputTransports": ["shared_memory"],
            "inputs": inputs,
            "parameters": parameters,
            "disabledParameters": [],
        }
    })
    .to_string()
}

fn inline_art_input(data_url: &str) -> Value {
    let (header, data_base64) = data_url
        .strip_prefix("data:")
        .and_then(|value| value.split_once(','))
        .expect("test image data URL");
    let mime = header
        .strip_suffix(";base64")
        .expect("base64 test image data URL");
    json!({
        "kind": "inline_resource",
        "mime": mime,
        "dataBase64": data_base64,
    })
}
