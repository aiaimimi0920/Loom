// Loom daemon tests fragment 18; included into the shared crate test module.
#[test]
fn daemon_otter_bridge_executes_mcp_image_search_art_node_image_output() {
    let _guard = lock_ignoring_poison(&ENV_LOCK);
    let root = unique_temp_dir("mcp-image-search-art-node");
    let runtime = test_daemon_runtime_from_config(&root, DaemonConfig::localhost(0));
    let image_data = test_png_base64();
    let image_fixture = HttpImageFixture::start(
        "image/png",
        loom_image_io::decode_data_url_bytes(&image_data).expect("decode test image"),
    );
    let fixture = current_test_binary_mcp_fixture_config_with_env(&[(
        "LOOM_DAEMON_MCP_FIXTURE_IMAGE_URL",
        image_fixture.url("/fixture.png"),
    )]);

    let saved_server = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request(
                "PUT",
                "/v1/mcp/servers/fixture",
                &[],
                Some(&fixture.to_string()),
            ),
        ),
        200,
    );
    assert_eq!(saved_server["server"]["id"], "fixture");

    let saved_tool = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request(
                "PUT",
                "/v1/tools/fixture-image-search-art",
                &[],
                Some(
                    r#"{
              "id": "fixture-image-search-art",
              "name": "Image Search",
              "description": "Execute fixture MCP image search through Otter bridge",
              "enabled": true,
              "execution": {
                "type": "mcp",
                "serverId": "fixture",
                "toolName": "brave_image_search"
              },
              "outputs": [
                {
                  "name": "output",
                  "label": "output",
                  "type": "image",
                  "execution_type": "image_buffer"
                }
              ],
              "metadata": {
                "permissionPolicy": { "network": { "allowLocalhost": true } }
              }
            }"#,
                ),
            ),
        ),
        200,
    );
    assert_eq!(saved_tool["tool"]["id"], "fixture-image-search-art");

    let started = start_test_otter_bridge(&runtime, r#"{"port":0}"#);
    let bridge_port = started["port"].as_u64().expect("bridge port") as u16;
    let mut socket = connect_otter_bridge_websocket(bridge_port, &root);

    socket
        .send(tungstenite::Message::Text(formal_art_execute_request(
            "mcp-image-search",
            "node-mcp-image-search",
            "fixture-image-search-art",
            None,
            json!({
                "query": "fixture cat",
                "count": 1,
                "safesearch": "off",
                "spellcheck": true
            }),
        )))
        .expect("send MCP image-search execute art node");
    let response = read_otter_terminal_response(&mut socket, "mcp-image-search");

    assert_eq!(response["status"], "succeeded", "response={response}");
    assert_eq!(response["data"]["nodeId"], "node-mcp-image-search");
    assert!(response["data"]["outputs"]["output"]["handle"].is_string());

    drop(socket);
    let stopped = stop_test_otter_bridge(&runtime);
    assert_eq!(stopped["running"], false);

    drop(runtime);
    fs::remove_dir_all(root).expect("cleanup mcp image-search art node root");
}

#[test]
fn daemon_shared_image_api_create_list_get_delete_contract() {
    let root = unique_temp_dir("shared-images-api");
    let runtime = test_daemon_runtime_from_config(&root, DaemonConfig::localhost(0));

    let created = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request(
                "POST",
                "/v1/shared-images",
                &[],
                Some(r#"{"width":1,"height":1,"format":"rgba8","data":[10,20,30,255]}"#),
            ),
        ),
        200,
    );
    let handle = created["image"]["handle"]
        .as_str()
        .expect("created shared image handle")
        .to_owned();

    assert_eq!(created["image"]["size"], 4);
    assert_eq!(created["image"]["width"], 1);
    assert_eq!(created["image"]["height"], 1);
    assert_eq!(created["image"]["format"], "rgba8");

    let listed = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request("GET", "/v1/shared-images", &[], None),
        ),
        200,
    );
    assert_eq!(listed["images"].as_array().expect("images").len(), 1);
    assert_eq!(listed["images"][0]["handle"], handle);

    let fetched = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request("GET", &format!("/v1/shared-images/{handle}"), &[], None),
        ),
        200,
    );
    assert_eq!(fetched["image"]["handle"], handle);
    assert_eq!(fetched["data"], serde_json::json!([10, 20, 30, 255]));
    let png = fetched["dataBase64"].as_str().expect("png data URL");
    assert!(png.starts_with("data:image/png;base64,"));
    let decoded = loom_image_io::decode_image_base64_to_rgba8(png).unwrap();
    assert_eq!(fetched["image"]["width"], decoded.width);
    assert_eq!(fetched["image"]["height"], decoded.height);
    assert_eq!(fetched["data"], json!(decoded.data));

    let deleted = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request("DELETE", &format!("/v1/shared-images/{handle}"), &[], None),
        ),
        200,
    );
    assert_eq!(deleted["deleted"], true);
    let listed = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request("GET", "/v1/shared-images", &[], None),
        ),
        200,
    );
    assert!(listed["images"].as_array().expect("images").is_empty());

    drop(runtime);
    fs::remove_dir_all(root).expect("cleanup shared images root");
}

#[test]
fn shared_memory_blank_buffer_dimensions_are_bounded_before_allocating() {
    // Exercise the arithmetic boundary, not a 128 MiB allocation.
    assert_eq!(rgba8_buffer_size(8192, 4096), Ok(128 * 1024 * 1024));
    assert!(rgba8_buffer_size(8192, 4097).is_err());
    assert!(rgba8_buffer_size(u32::MAX, u32::MAX).is_err());
    let store = Arc::new(Mutex::new(SharedImageStore::new()));
    for invalid in [
        r#"{"width":1,"height":0}"#,
        r#"{"width":8192,"height":4097}"#,
    ] {
        assert_eq!(create_shared_memory_buffer(invalid, &store).unwrap().0, 400);
    }
    assert!(store.lock().unwrap().list().is_empty());
    let (status, body) = create_shared_memory_buffer(r#"{"width":2,"height":1}"#, &store).unwrap();
    assert_eq!(status, 200);
    let response: Value = serde_json::from_str(&body).unwrap();
    let handle = response["handle"].as_str().unwrap();
    assert_eq!(store.lock().unwrap().read_rgba8(handle).unwrap(), [0; 8]);
    // Cross a page boundary and include a partial final page.
    let (status, body) =
        create_shared_memory_buffer(r#"{"width":1025,"height":2}"#, &store).unwrap();
    assert_eq!(status, 200);
    let response: Value = serde_json::from_str(&body).unwrap();
    let second = response["handle"].as_str().unwrap();
    assert_ne!(second, handle);
    assert_eq!(store.lock().unwrap().read_rgba8(second).unwrap(), [0; 8200]);
    #[cfg(windows)]
    assert_eq!(
        SharedImageStore::new()
            .read_rgba8_or_open(second, 8200)
            .unwrap(),
        [0; 8200]
    );
}

#[test]
#[ignore = "manual timing sample for shared image GET; no machine-specific pass threshold"]
fn shared_image_get_timing_sample() {
    let store = Arc::new(Mutex::new(SharedImageStore::new()));
    let (width, height) = (640, 480);
    let pixels = (0..width * height * 4).map(|i| (i % 251) as u8).collect();
    let handle = store
        .lock()
        .unwrap()
        .create_rgba8(width, height, pixels)
        .unwrap()
        .handle;
    let mut samples = Vec::new();
    let mut size = 0;
    for _ in 0..7 {
        let start = Instant::now();
        let (status, body) = get_shared_image(&handle, &store).unwrap();
        samples.push(start.elapsed());
        assert_eq!(status, 200);
        size = std::hint::black_box(body).len();
    }
    samples.sort();
    println!(
        "{width}x{height} shared image GET: median {:?}, {size} response bytes",
        samples[3]
    );
}

#[test]
fn daemon_image_helper_converts_base64_to_rgba_buffer() {
    let root = unique_temp_dir("image-helper-base64");
    let runtime = test_daemon_runtime_from_config(&root, DaemonConfig::localhost(0));

    let response = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request(
                "POST",
                "/v1/image-helpers/convert",
                &[],
                Some(
                    &serde_json::json!({
                        "sourceType": "image_base64",
                        "targetType": "image_buffer",
                        "data": test_png_base64()
                    })
                    .to_string(),
                ),
            ),
        ),
        200,
    );

    assert_eq!(response["image"]["width"], 1);
    assert_eq!(response["image"]["height"], 1);
    assert_eq!(response["image"]["format"], "rgba8");
    assert_eq!(response["image"]["size"], 4);
    assert_eq!(response["data"], serde_json::json!([10, 20, 30, 255]));

    drop(runtime);
    fs::remove_dir_all(root).expect("cleanup image helper base64 root");
}

#[test]
fn daemon_image_helper_preserves_rgba_and_rejects_malformed_passthrough() {
    let root = unique_temp_dir("image-helper-rgba");
    let path = root.join("alpha.png");
    let pixels = [19, 90, 17, 0, 255, 3, 45, 128];
    let url = loom_image_io::rgba8_to_png_data_url(2, 1, &pixels).unwrap();
    fs::write(&path, loom_image_io::decode_data_url_bytes(&url).unwrap()).unwrap();
    let expected = json!({
        "image": {"format": "rgba8", "width": 2, "height": 1, "size": 8},
        "data": pixels,
    });
    for source in [
        json!({"sourceType":"image_path","targetType":"image_buffer","path":path}),
        json!({"sourceType":"image_buffer","targetType":"image_buffer","width":2,"height":1,"data":pixels}),
        json!({"sourceType":"image_base64","targetType":"image_buffer","data":url}),
    ] {
        let (status, body) = convert_image_helper(&source.to_string()).unwrap();
        assert_eq!(status, 200);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), expected);
    }
    for (w, h, len) in [
        (0, 1, 0),
        (1, 0, 0),
        (u32::MAX, u32::MAX, 0),
        (2, 1, 7),
        (2, 1, 9),
    ] {
        let request = json!({"sourceType":"image_buffer","targetType":"image_buffer",
            "width":w, "height":h, "data":vec![0;len]});
        let (status, _) = convert_image_helper(&request.to_string()).unwrap();
        assert_eq!(status, 400, "{w}x{h} with {len} bytes");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn daemon_image_helper_converts_path_to_base64() {
    let root = unique_temp_dir("image-helper-path");
    let image_path = root.join("pixel.png");
    let data_url = test_png_base64();
    fs::write(
        &image_path,
        BASE64
            .decode(data_url.split_once(',').expect("data URL").1)
            .expect("decode test png"),
    )
    .expect("write image fixture");
    let runtime = test_daemon_runtime_from_config(&root, DaemonConfig::localhost(0));

    let response = expect_json_text_route_response(
        route_request(
            &runtime,
            &parsed_request(
                "POST",
                "/v1/image-helpers/convert",
                &[],
                Some(
                    &serde_json::json!({
                        "sourceType": "image_path",
                        "targetType": "image_base64",
                        "path": image_path.display().to_string()
                    })
                    .to_string(),
                ),
            ),
        ),
        200,
    );

    assert!(response["dataBase64"]
        .as_str()
        .expect("data URL")
        .starts_with("data:image/png;base64,"));
    let rgba = loom_image_io::decode_image_base64_to_rgba8(
        response["dataBase64"].as_str().expect("data URL"),
    )
    .expect("decode converted path");
    assert_eq!(rgba.data, vec![10, 20, 30, 255]);

    drop(runtime);
    fs::remove_dir_all(root).expect("cleanup image helper root");
}
