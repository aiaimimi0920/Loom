use super::*;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;

fn fixture(enabled: bool) -> Value {
    let row = |id: &str| {
        json!({
            "hostId": id, "name": "Office", "online":true,"enabled":enabled,
            "status": if enabled {"awaiting_consent"} else {"disabled"},
            "version":null,"code":null,"herdr":false,"nodeToken":"SECRET"
        })
    };
    json!({"packageConfigured":true,"devices":[row("device-a"),row("device-b")],"url":"SECRET"})
}

#[test]
fn otter_admin_uses_one_local_request_and_only_device_ids() {
    for action in ["status", "enable", "update", "disable"] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let enabled = action != "disable";
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut header = String::new();
            while !header.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut header).unwrap() > 0 && header.len() < 4096);
            }
            let method = if action == "status" { "GET" } else { "POST" };
            assert!(header.starts_with(&format!(
                "{method} /v1/orch-uplink/otter-compute HTTP/1.1\r\n"
            )));
            assert!(header.contains("Authorization: Bearer test-token\r\n"));
            let length = header
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "));
            if method == "GET" {
                assert!(length.is_none());
            } else {
                let mut payload = vec![0; length.unwrap().parse::<usize>().unwrap()];
                reader.read_exact(&mut payload).unwrap();
                assert_eq!(
                    serde_json::from_slice::<Value>(&payload).unwrap(),
                    json!({"action":action,"deviceIds":["device-b","device-a"]})
                );
            }
            let reply = fixture(enabled).to_string();
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        });
        let command = format!("otter-{action}");
        let mut args = vec![
            "loom",
            "orch",
            &command,
            "--daemon-url",
            &url,
            "--daemon-token",
            "test-token",
        ];
        if action != "status" {
            args.extend(["device-b", "device-a"]);
        }
        let mut output = Vec::new();
        run_cli_with_writer(args, &mut output).unwrap();
        server.join().unwrap();
        let view: Value = serde_json::from_slice(&output).unwrap();
        assert!(!view.to_string().contains("SECRET"));
        assert_eq!(view["devices"][0]["enabled"], enabled);
        assert_eq!(
            view["devices"][0]["status"],
            if enabled {
                "awaiting_consent"
            } else {
                "disabled"
            }
        );
    }
}

#[test]
fn otter_admin_rejects_untrusted_targets_arguments_and_partial_receipts() {
    for (url, args) in [
        ("http://192.168.1.8:8765", vec!["otter-status"]),
        ("http://127.0.0.1:1", vec!["otter-status", "device-a"]),
        ("http://127.0.0.1:1", vec!["otter-enable"]),
        (
            "http://127.0.0.1:1",
            vec!["otter-disable", "device-a", "device-a"],
        ),
        (
            "http://127.0.0.1:1",
            vec!["otter-update", "https://bad.example"],
        ),
        (
            "http://127.0.0.1:1",
            vec!["otter-enable", "device-a", "--herdr-config", "private"],
        ),
    ] {
        let mut command = vec![
            "loom",
            "orch",
            "--daemon-url",
            url,
            "--daemon-token",
            "test-token",
        ];
        command.extend(args);
        let err = run_cli_with_writer(command, &mut Vec::new())
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("invalid Otter") || err.contains("local Loom daemon"));
    }
    assert!(public_view(&fixture(true), "disable", &["device-a"]).is_err());
    assert!(public_view(&fixture(false), "enable", &["device-b"]).is_err());
    assert!(public_view(&fixture(true), "enable", &["device-a", "device-c"]).is_err());
    let mut reply = fixture(true);
    reply["devices"][0]["hostId"] = json!("device-b");
    assert!(public_view(&reply, "status", &[]).is_err());
}
