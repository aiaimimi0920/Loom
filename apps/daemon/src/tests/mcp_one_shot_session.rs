// Real loopback HTTP transport; no external MCP server, plugins, or credentials.
#[test]
fn one_shot_mcp_routes_close_assigned_sessions_without_changing_the_operation_outcome() {
    let _guard = lock_ignoring_poison(&ENV_LOCK);
    let _local = TestEnvOverride::new("LOOM_MCP_ALLOW_LOCAL_SERVERS", Some("1".as_ref()));
    for (probe, fail_at) in [
        (true, ""),
        (true, "initialize"),
        (true, "tools/list"),
        (false, "initialize"),
        (false, "tools/call"),
        (false, "DELETE"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let mut closed = 0;
            let mut operations = 0;
            for connection in listener.incoming() {
                let mut stream = connection.unwrap();
                let request = read_cloud_fixture_request(&mut stream);
                if request.is_empty() {
                    break;
                } // end-of-test wakeup, including on the old client
                let (head, body) = request.split_once("\r\n\r\n").unwrap();
                if head.starts_with("DELETE ") {
                    assert!(head
                        .to_ascii_lowercase()
                        .contains("mcp-session-id: fixture-session"));
                    closed += 1;
                    let status = if fail_at == "DELETE" {
                        "503 Unavailable"
                    } else {
                        "204 No Content"
                    };
                    write_cloud_fixture_response(&mut stream, status, "application/json", "");
                    continue;
                }
                let message: Value = serde_json::from_str(body).unwrap();
                let method = message["method"].as_str().unwrap();
                if method == "notifications/initialized" {
                    write_cloud_fixture_response(
                        &mut stream,
                        "202 Accepted",
                        "application/json",
                        "",
                    );
                    continue;
                }
                let mut reply = json!({"jsonrpc":"2.0", "id":message["id"]});
                let session_header = if method == "initialize" {
                    reply["result"] = json!({
                        "protocolVersion": if fail_at == method { json!("invalid") } else { message["params"]["protocolVersion"].clone() },
                        "serverInfo":{"name":"fixture","version":"1"}, "capabilities":{"tools":{}}
                    });
                    "MCP-Session-Id: fixture-session\r\n"
                } else {
                    operations += 1;
                    assert_eq!(method, if probe { "tools/list" } else { "tools/call" });
                    if method == fail_at {
                        reply["error"] = json!({"code":-32603, "message":"fixture failure"});
                    } else {
                        reply["result"] = if !probe {
                            json!({"content":[]})
                        } else if operations == 1 {
                            assert!(message["params"].get("cursor").is_none());
                            json!({"tools":[{"name":"first"}], "nextCursor":" opaque.page/2 "})
                        } else {
                            assert_eq!(message["params"]["cursor"], " opaque.page/2 ");
                            json!({"tools":[{"name":"second"}]})
                        };
                    }
                    ""
                };
                let body = reply.to_string();
                write!(stream, "HTTP/1.1 200 OK\r\n{session_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            (closed, operations)
        });
        let url = format!("http://{addr}/mcp");
        let config = McpServerConfig::remote("one-shot", "One Shot", &url);
        let result = if probe {
            test_mcp_connection(&serde_json::to_string(&config).unwrap())
        } else {
            call_mcp_tool(
                &json!({"transport":config.transport,"url":url,"toolName":"echo","toolArgs":{}})
                    .to_string(),
            )
        };
        TcpStream::connect(addr)
            .unwrap()
            .shutdown(Shutdown::Both)
            .unwrap();
        let (closed, operations) = server.join().unwrap();
        let (status, body) = result.unwrap();
        let reply: Value = serde_json::from_str(&body).unwrap();
        let success = matches!(fail_at, "" | "DELETE");
        if probe {
            assert_eq!(status, 200);
            assert_eq!(reply["success"], success, "{body}");
            if success {
                assert_eq!(reply["tools"], json!([{"name":"first"},{"name":"second"}]));
            }
        } else if success {
            assert_eq!(status, 200);
            assert_eq!(reply["status"], "succeeded");
        } else {
            assert_eq!(status, 502);
            assert_eq!(
                reply["error"]["code"],
                if fail_at == "initialize" {
                    "mcp_initialize_failed"
                } else {
                    "mcp_tool_call_failed"
                }
            );
        }
        assert_eq!(
            operations,
            usize::from(fail_at != "initialize") + usize::from(probe && success)
        );
        assert_eq!(
            closed, 1,
            "assigned session not closed: probe={probe}, fail_at={fail_at}"
        );
    }
}
