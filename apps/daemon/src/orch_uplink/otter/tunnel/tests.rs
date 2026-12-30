use super::*;
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
};
mod outputs;

const HOST: &str = "device-otter-test";
const WAIT: Duration = Duration::from_secs(8);

fn owner(id: &InstallationIdentity, port: u16) -> Owner {
    let ws = "a".repeat(64);
    let grant = super::super::Grant {
        epoch: 7,
        key: "device-key".into(),
        machine: None,
        grant_id: "b".repeat(32),
        batch: "c".repeat(32),
        manifest: None,
        refresh: false,
    };
    Owner {
        issuer: "https://issuer.test".into(),
        principal: "owner".into(),
        audience: format!("http://127.0.0.1:{port}"),
        loom_id: id.loom_id.clone(),
        public_key: id.public_key.clone(),
        ws_url: Some(format!("ws://127.0.0.1:{port}/w/{ws}/v1/nodes/ws")),
        workspace: Some(ws),
        binding_version: 2,
        enrollment_generation: 3,
        shared_device_ids: [HOST.into()].into(),
        otter_compute: [(HOST.into(), grant)].into(),
        can_execute: true,
        ..Default::default()
    }
}

fn auth(node: &str) -> Value {
    json!({"type":"authenticate","node_id":node,"node_token":"","attempt_version":1,
        "profile":{"node_id":node,"display_name":node,"os":"windows", "agents":[], "apps":[],
            "tags":["loom-managed-v1","loom-otter-v1","loom-output-v1","loom-bundle-v1","herdr:v1:agent:codex:Demo"],
            "workspaces":[{"project_id":"Demo","root_path":"C:\\Projects\\Demo","is_primary_worktree":true,"git_branch":null,"lan_git_url":null}],
            "lan":{"lan_segment_id":"","local_ips":[],"peer_probe_port":null,"project_origin_id":null},
            "metrics":{"max_concurrency":1,"cpu_usage_pct":0.0,"free_mem_mib":512,"free_disk_gib":5,"active_tasks":0},
            "online":true,"last_heartbeat_ms":1}})
}

fn heartbeat(frame: &Value) -> Value {
    json!({"type":"heartbeat","node_id":frame["node_id"],"metrics":frame["profile"]["metrics"],
        "workspaces":frame["profile"]["workspaces"],"ts_ms":2})
}

#[test]
fn only_current_shared_device_and_enrolled_origin_can_start() {
    let mut s = owner(&InstallationIdentity::from_secret_bytes([4; 32]), 54321);
    let path = Path::new(".");
    let id = node_id(&s, HOST);
    assert_eq!(Pairing::new(path, &s, HOST).unwrap().node, id);
    assert!(Pairing::new(path, &s, "another").is_err());
    assert_ne!(id, node_id(&s, crate::LOCAL_REGISTRY_HOST));
    s.enrollment_generation += 1;
    assert_ne!(id, node_id(&s, HOST));
    s.shared_device_ids.clear();
    assert!(Pairing::new(path, &s, HOST).is_err());
    s.shared_device_ids.insert(HOST.into());
    s.ws_url = Some("wss://example.invalid/v1/nodes/ws".into());
    assert!(Pairing::new(path, &s, HOST).is_err());
}

#[test]
fn credential_substitution_readmission_and_workspace_changes_are_denied() {
    let f = auth("node");
    for (path, bad) in [
        ("/node_id", json!("other")),
        ("/node_token", json!("supplied")),
        ("/profile/node_id", json!("other")),
        ("/profile/tags", json!(["loom-managed-v1"])),
        (
            "/profile/workspaces/0/root_path",
            json!("C:/Projects/../Demo"),
        ),
        ("/profile/tags/4", json!("herdr:v1:agent:codex:Other")),
    ] {
        let mut value = f.clone();
        *value.pointer_mut(path).unwrap() = bad;
        assert!(Scope::authenticate(&value.to_string(), "node").is_err());
    }
    let (scope, _) = Scope::authenticate(&f.to_string(), "node").unwrap();
    assert!(scope.upstream(&f.to_string()).is_err());
    assert!(scope.upstream(&"x".repeat(LIMIT + 1)).is_err());
    let mut hb = heartbeat(&f);
    hb["workspaces"][0]["root_path"] = json!("C:/Other/Demo");
    assert!(scope.upstream(&hb.to_string()).is_err());
    assert!(scope
        .downstream(
            r#"{"type":"welcome","node_id":"wrong","server_time_ms":1}"#,
            false,
        )
        .is_err());
    assert!(scope
        .downstream(r#"{"type":"ping","value":"secr\u0065t"}"#, true)
        .and_then(|v| frames::safe_reply(&v, "secret"))
        .is_err());
    let (tx, _rx) = sync_channel(1);
    enqueue(&tx, "one".into()).unwrap();
    assert_eq!(
        enqueue(&tx, "two".into()).unwrap_err().code,
        "orch_otter_backpressure"
    );
}

#[test]
fn dispatch_is_pinned_to_approved_project_and_resident_grants_are_not_exposed() {
    let (scope, _) = Scope::authenticate(&auth("node").to_string(), "node").unwrap();
    let send = |v: &Value| {
        scope
            .downstream(&v.to_string(), true)
            .and_then(|frame| frames::safe_reply(&frame, "secret"))
    };
    let mut task = json!({"type":"dispatch_task", "task": {"task_id":"task", "assigned_node_id":"node", "retry_count":0,
        "req":{"project_id":"Demo", "pinned_node_id":"node", "requires_approval":true,"max_retries":0,"resource_leases":[],
            "payload":{"kind":"build_test","command":"cargo","args":["check"],"env":{}}},
        "granted_leases":[], "sync_plan":{"strategy":"local_closed_loop","workspace_path":"C:\\Projects\\Demo"}}});
    assert!(send(&task).is_ok());
    for (path, bad) in [
        ("/task/assigned_node_id", json!("other")),
        ("/task/req/requires_approval", json!(false)),
        ("/task/req/project_id", json!("Other")),
        ("/task/sync_plan/workspace_path", json!("C:/Other/Demo")),
        ("/task/granted_leases", json!([{}])),
    ] {
        let mut value = task.clone();
        *value.pointer_mut(path).unwrap() = bad;
        assert!(send(&value).is_err());
    }
    task["task"]["req"]["payload"] = json!({"kind":"agent_dispatch","agent":"codex","session_mode":"herdr_interactive","extra_args":[],"role_template":"reviewer"});
    task["task"]["session"] = json!({"mode":"herdr_interactive","node_id":"node"});
    task["delegated_mcp_token"] = json!("orch_mcp_ask1_fixture");
    assert!(!send(&task).unwrap().contains("orch_mcp_ask1_"));
    task["task"]["req"]["payload"]["role_template"] = json!("implementer");
    assert!(send(&task).is_err());
}

fn accept(listener: &TcpListener) -> TcpStream {
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((tcp, _)) => {
                tcp.set_nonblocking(false).unwrap();
                tcp.set_read_timeout(Some(WAIT)).unwrap();
                tcp.set_write_timeout(Some(WAIT)).unwrap();
                return tcp;
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock && start.elapsed() < WAIT => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("{e}"),
        }
    }
}

fn request(listener: &TcpListener, path: &str) -> (TcpStream, Value) {
    let mut tcp = accept(listener);
    let mut reader = BufReader::new(&mut tcp);
    let mut headers = (&mut reader).lines().map(Result::unwrap);
    assert_eq!(headers.next().unwrap(), format!("POST {path} HTTP/1.1"));
    let mut len = None;
    for h in headers.take_while(|s| !s.is_empty()) {
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse::<usize>().ok();
        }
    }
    let mut buf = vec![0u8; len.filter(|n| *n <= LIMIT).unwrap()];
    reader.read_exact(&mut buf).unwrap();
    (tcp, serde_json::from_slice(&buf).unwrap())
}

fn respond(mut tcp: TcpStream, receipt: &str) {
    write!(
        tcp,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{receipt}",
        receipt.len()
    )
    .unwrap();
}

fn post(listener: &TcpListener, path: &str, receipt: Value) -> Value {
    let (tcp, body) = request(listener, path);
    respond(tcp, &receipt.to_string());
    body
}

fn receive(t: &mut Tunnel) -> Value {
    let start = Instant::now();
    loop {
        if let Some(text) = t.poll().unwrap() {
            return serde_json::from_str(&text).unwrap();
        }
        assert!(start.elapsed() < WAIT);
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn wrong_node_and_expired_pairing_receipts_never_reach_completion() {
    let root = tempfile::tempdir().unwrap();
    let id =
        InstallationIdentity::load_or_create(root.path(), "https://issuer.test", "owner", false)
            .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let s = owner(&id, listener.local_addr().unwrap().port());
    let node = node_id(&s, HOST);
    let frame = auth(&node).to_string();
    let server = thread::spawn(move || {
        let path = format!("/w/{}/v1/looms/{}/otter-pair", "a".repeat(64), id.loom_id);
        for (target, expires) in [("wrong", now_ms() + 60_000), (node.as_str(), 0)] {
            post(
                &listener,
                &path,
                json!({"nodeId":target,"expiresAt":expires,"pairingCode":format!("orch_loom_{}", "b".repeat(48))}),
            );
        }
    });
    for _ in 0..2 {
        let mut t = Tunnel::start(root.path(), &s, HOST, &frame).unwrap();
        let start = Instant::now();
        loop {
            match t.poll() {
                Err(e) => {
                    assert_eq!(e.code, "orch_otter_pair_invalid");
                    break;
                }
                Ok(None) if start.elapsed() < WAIT => thread::sleep(Duration::from_millis(5)),
                _ => panic!("invalid receipt should fail closed"),
            }
        }
    }
    server.join().unwrap();
}

#[test]
fn real_loopback_pairs_once_injects_only_upstream_and_reclaims_sockets() {
    let root = tempfile::tempdir().unwrap();
    let id =
        InstallationIdentity::load_or_create(root.path(), "https://issuer.test", "owner", false)
            .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let s = owner(&id, listener.local_addr().unwrap().port());
    let node = node_id(&s, HOST);
    let frame = auth(&node);
    let expected = frame.clone();
    let origin = s.audience.clone();
    let worker = thread::spawn(move || {
        let workspace = "a".repeat(64);
        let code = format!("orch_loom_{}", "b".repeat(48));
        let token = format!("orch_node_{}", "d".repeat(48));
        let path = format!("/w/{workspace}/v1/looms/{}/otter-pair", id.loom_id);
        let body = post(
            &listener,
            &path,
            json!({"nodeId":node, "pairingCode":code,"expiresAt":now_ms()+60_000}),
        );
        assert_eq!(body["hostId"], HOST);
        let epoch = "bdb339768bc5e4fecbe55a442056919b2b325907d49bcbf3bf8de13781996a83";
        assert_eq!(body["computeEpoch"], epoch);
        assert!(!body.to_string().contains(&"b".repeat(32)));
        let (_, signature) = id
            .sign_json(&json!([
                "loom.otter-pair.v1",
                origin,
                workspace,
                id.loom_id,
                2,
                3,
                HOST,
                epoch,
                body["timestamp"],
                body["nonce"]
            ]))
            .unwrap();
        assert_eq!(body["signature"], signature);
        let complete = post(
            &listener,
            &format!("/w/{workspace}/v1/pairing/complete"),
            json!({"node_id":node,"node_token":token}),
        );
        assert_eq!(
            complete,
            json!({"pairing_code":code,"profile":expected["profile"]})
        );
        for _ in 0..2 {
            let mut ws = tungstenite::accept_hdr(
                accept(&listener),
                |req: &tungstenite::handshake::server::Request, response| {
                    assert_eq!(req.uri().path(), format!("/w/{workspace}/v1/nodes/ws"));
                    Ok(response)
                },
            )
            .unwrap();
            let read = |ws: &mut tungstenite::WebSocket<TcpStream>| -> Value {
                serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap()
            };
            let first = read(&mut ws);
            assert_eq!(first["node_id"], node);
            assert!(first["node_token"] == token);
            ws.send(Message::Text(
                json!({"type":"welcome","node_id":node,"server_time_ms":5}).to_string(),
            ))
            .unwrap();
            assert_eq!(read(&mut ws), heartbeat(&expected));
            ws.send(Message::Text(json!({"type":"ping","ts_ms":9}).to_string()))
                .unwrap();
            let error = ws.read().unwrap_err();
            assert!(
                !matches!(error,tungstenite::Error::Io(e) if matches!(e.kind(),ErrorKind::TimedOut|ErrorKind::WouldBlock))
            );
        }
    });
    for _ in 0..2 {
        let mut tunnel = Tunnel::start(root.path(), &s, HOST, &frame.to_string()).unwrap();
        assert!(Tunnel::start(root.path(), &s, HOST, &frame.to_string()).is_err());
        assert!(tunnel.send(&heartbeat(&frame).to_string()).is_err());
        assert_eq!(
            receive(&mut tunnel),
            json!({"type":"welcome","node_id":frame["node_id"],"server_time_ms":5})
        );
        tunnel.send(&heartbeat(&frame).to_string()).unwrap();
        assert_eq!(receive(&mut tunnel), json!({"type":"ping","ts_ms":9}));
        drop(tunnel);
    }
    worker.join().unwrap();
}
