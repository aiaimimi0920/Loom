//! Executable stdio MCP fixture server.

use super::*;

pub(super) const MCP_FIXTURE_ARGS: [&str; 4] = [
    "mcp::tests::fixture_server::mcp_fixture_server",
    "--exact",
    "--ignored",
    "--nocapture",
];

#[test]
#[ignore = "child fixture launched by MCP stdio tests"]
pub(super) fn mcp_fixture_server() {
    assert_eq!(std::env::var("LOOM_MCP_FIXTURE_SERVER").as_deref(), Ok("1"));
    run_mcp_fixture_server();
    std::process::exit(0);
}

pub(super) fn current_test_binary_fixture_config() -> McpServerConfig {
    let exe = std::env::current_exe().expect("current test executable");
    let mut config = McpServerConfig::new("fixture", "Fixture MCP", exe.display().to_string());
    for arg in MCP_FIXTURE_ARGS {
        config = config.arg(arg);
    }
    config.env("LOOM_MCP_FIXTURE_SERVER", "1")
}

pub(super) fn run_mcp_fixture_server() {
    let fixture_mode = std::env::var("LOOM_MCP_FIXTURE_MODE").ok();
    match fixture_mode.as_deref() {
        Some("hang") => {
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        Some("stderr-flood") => {
            let mut stderr = std::io::stderr().lock();
            for _ in 0..256 {
                stderr
                    .write_all(&[b'e'; 8192])
                    .expect("write stderr fixture chunk");
            }
            stderr.flush().expect("flush stderr fixture");
        }
        Some("stderr-secret") => {
            // Deliberately emit only this synthetic marker to exercise stderr redaction.
            // Never read an inherited credential into fixture diagnostics.
            eprintln!("fixture failed with credential fixture-stdio-secret");
            std::thread::sleep(Duration::from_millis(50));
            return;
        }
        _ => {}
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();

    for line in stdin.lock().lines() {
        let line = line.expect("fixture stdin line");
        let Ok(request) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let method = request["method"].as_str().unwrap_or_default();
        if fixture_mode.as_deref() == Some("invalid-json-flood") {
            for _ in 0..=MCP_MAX_MALFORMED_MESSAGES {
                writeln!(stdout, "not-json").expect("write malformed fixture response");
            }
            stdout.flush().expect("flush malformed fixture responses");
            continue;
        }
        match method {
            "initialize" => {
                let requested_version = request["params"]["protocolVersion"]
                    .as_str()
                    .unwrap_or_default();
                let reject = fixture_mode.as_deref() == Some("reject-all-protocols")
                    || (fixture_mode.as_deref() == Some("reject-preferred")
                        && requested_version == MCP_PREFERRED_PROTOCOL_VERSION);
                let response = if reject {
                    serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": request["id"].clone(),
                        "error": {
                            "code": -32602,
                            "message": format!("unsupported protocol version {requested_version}")
                        }
                    })
                } else {
                    serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": request["id"].clone(),
                        "result": {
                            "protocolVersion": if fixture_mode.as_deref() == Some("reject-preferred") {
                                requested_version
                            } else {
                                "2024-11-05"
                            },
                            "capabilities": { "tools": {} },
                            "serverInfo": {
                                "name": "loom-fixture",
                                "version": "0.1.0"
                            }
                        }
                    })
                };
                write_fixture_response(&mut stdout, response);
            }
            "notifications/initialized" => {}
            "tools/list" if fixture_mode.as_deref() == Some("paged-tools") => {
                let result = match request["params"].get("cursor") {
                    None => {
                        serde_json::json!({
                            "tools": [{"name": "first", "description": "First page"}],
                            "nextCursor": " opaque/2 ",
                            "_meta": {"fixture": true}
                        })
                    }
                    Some(cursor) if cursor == " opaque/2 " => {
                        serde_json::json!({"tools":[{"name":"later","inputSchema":{"type":"object"}}]})
                    }
                    _ => panic!("unexpected fixture cursor"),
                };
                write_fixture_response(
                    &mut stdout,
                    serde_json::json!({"jsonrpc":"2.0", "id":request["id"], "result":result}),
                );
            }
            "tools/list" => write_fixture_response(
                &mut stdout,
                serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": request["id"].clone(),
                    "result": {
                        "tools": [
                            {
                                "name": "echo",
                                "description": "Echo arguments",
                                "inputSchema": {
                                    "type": "object",
                                    "properties": {
                                        "text": { "type": "string" }
                                    }
                                }
                            }
                        ]
                    }
                }),
            ),
            "tools/call" => {
                let text = request["params"]["arguments"]["text"]
                    .as_str()
                    .unwrap_or_default();
                write_fixture_response(
                    &mut stdout,
                    serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": request["id"].clone(),
                        "result": {
                            "content": [
                                {
                                    "type": "text",
                                    "text": text
                                }
                            ]
                        }
                    }),
                );
            }
            _ => write_fixture_response(
                &mut stdout,
                serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": request["id"].clone(),
                    "error": {
                        "code": -32601,
                        "message": format!("unknown method {method}")
                    }
                }),
            ),
        }
    }
}

pub(super) fn write_fixture_response(stdout: &mut impl Write, response: serde_json::Value) {
    writeln!(
        stdout,
        "\n{}",
        serde_json::to_string(&response).expect("serialize fixture response")
    )
    .expect("write fixture response");
    stdout.flush().expect("flush fixture response");
}
