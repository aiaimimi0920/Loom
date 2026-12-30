use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};

const CHUNK: usize = 384 * 1024;

fn dispatch(node: &str, task: &str) -> Value {
    json!({"type":"dispatch_task","task":{
        "state":"dispatched","task_id":task,"created_at_ms":99,"assigned_node_id":node,"retry_count":0,
        "req":{"project_id":"Demo","pinned_node_id":node,"requires_approval":true,"max_retries":0,
            "resource_leases":[],"required_tags":["loom-output-v1"],
            "payload":{"kind":"build_test","command":"rustc","args":["main.rs","-o","demo.exe"],"env":{}}},
        "granted_leases":[],"sync_plan":{"strategy":"local_closed_loop","workspace_path":"C:\\Projects\\Demo"}}})
}

fn state(task: &str, state: &str) -> Value {
    json!({"type":"task_state_update","task_id":task,"state":state})
}

fn part(node: &str, task: &str, idx: usize, data: &[u8]) -> Value {
    let chunk = &data[idx * CHUNK..data.len().min((idx + 1) * CHUNK)];
    json!({"type":"otter_output","node_id":node,"task":task,"idx":idx,"created":99,
        "hash":format!("{:x}", Sha256::digest(data)),"size":data.len(),"data":STANDARD.encode(chunk)})
}

fn ack(tunnel: &mut Tunnel, frame: &Value, ok: bool) {
    assert_eq!(
        receive(tunnel),
        json!({"type":"otter_output_ack","task":frame["task"],"idx":frame["idx"],"ok":ok})
    );
}

fn upload(tunnel: &mut Tunnel, frame: &Value, ok: bool) {
    tunnel.send(&frame.to_string()).unwrap();
    ack(tunnel, frame, ok);
}

fn serve(listener: TcpListener, loom: String, node: String) {
    let prefix = format!("/w/{}/v1", "a".repeat(64));
    let path = format!("{prefix}/loom-outputs");
    let token = format!("orch_node_{}", "d".repeat(48));
    post(
        &listener,
        &format!("{prefix}/looms/{loom}/otter-pair"),
        json!({"nodeId":node,"pairingCode":format!("orch_loom_{}","b".repeat(48)),"expiresAt":now_ms()+60_000}),
    );
    post(
        &listener,
        &format!("{prefix}/pairing/complete"),
        json!({"node_id":node,"node_token":token}),
    );
    let mut ws = tungstenite::accept(accept(&listener)).unwrap();
    let read = |ws: &mut tungstenite::WebSocket<TcpStream>| -> Value {
        serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap()
    };
    assert!(read(&mut ws)["node_token"] == token);
    ws.send(Message::Text(
        json!({"type":"welcome","node_id":node,"server_time_ms":1}).to_string(),
    ))
    .unwrap();

    ws.send(Message::Text(dispatch(&node, "build").to_string()))
        .unwrap();
    assert_eq!(read(&mut ws), state("build", "running"));
    for idx in 0..2 {
        let body = post(&listener, &path, json!({"ok":true}));
        let mut expected = part(&node, "build", idx, &vec![43; CHUNK + 1]);
        expected.as_object_mut().unwrap().remove("type");
        expected["action"] = json!("part");
        expected["token"] = json!(token);
        assert!(body == expected);
    }
    assert_eq!(read(&mut ws), state("build", "succeeded"));

    ws.send(Message::Text(dispatch(&node, "denied").to_string()))
        .unwrap();
    let (tcp, body) = request(&listener, &path);
    assert_eq!(body["task"], "denied");
    respond(tcp, r#"{"ok":false,"ok":true}"#);
    assert_eq!(read(&mut ws), state("denied", "failed"));

    ws.send(Message::Text(dispatch(&node, "cancel").to_string()))
        .unwrap();
    let (tcp, body) = request(&listener, &path);
    assert_eq!(body["task"], "cancel");
    ws.send(Message::Text(
        json!({"type":"cancel_task","task_id":"cancel"}).to_string(),
    ))
    .unwrap();
    // The WebSocket must still handle cancellation while HTTP is blocked.
    assert_eq!(read(&mut ws), state("cancel", "cancelled"));
    respond(tcp, r#"{"ok":true}"#);
    assert_eq!(read(&mut ws)["type"], "heartbeat");
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[test]
fn outputs_are_private_scoped_sequential_and_not_retried_after_uncertain_ack() {
    let root = tempfile::tempdir().unwrap();
    let id =
        InstallationIdentity::load_or_create(root.path(), "https://issuer.test", "owner", false)
            .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let owner = owner(&id, listener.local_addr().unwrap().port());
    let node = node_id(&owner, HOST);
    let server_node = node.clone();
    let server = thread::spawn(move || serve(listener, id.loom_id, server_node));
    let auth = auth(&node);
    let mut t = Tunnel::start(root.path(), &owner, HOST, &auth.to_string()).unwrap();
    assert_eq!(receive(&mut t)["type"], "welcome");
    assert_eq!(receive(&mut t), dispatch(&node, "build"));
    t.send(&state("build", "running").to_string()).unwrap();
    for (field, bad) in [
        ("node_id", json!("other")),
        ("task", json!("other")),
        ("created", json!(98)),
        ("idx", json!(1)),
        ("hash", json!("0".repeat(64))),
        ("action", json!("read")),
        ("token", json!("injected")),
        ("size", json!(16 * 1024 * 1024 + 1)),
        ("data", json!("@@@@")),
    ] {
        let mut f = part(&node, "build", 0, b"a");
        f[field] = bad;
        upload(&mut t, &f, false);
    }
    let data = vec![43; CHUNK + 1];
    upload(&mut t, &part(&node, "build", 0, &data), true);
    upload(&mut t, &part(&node, "build", 0, &data), false);
    upload(&mut t, &part(&node, "build", 1, &data), true);
    t.send(&state("build", "succeeded").to_string()).unwrap();
    assert_eq!(receive(&mut t), dispatch(&node, "denied"));
    upload(&mut t, &part(&node, "build", 0, b"a"), false);
    let denied = part(&node, "denied", 0, &data);
    upload(&mut t, &denied, false);
    upload(&mut t, &denied, false);
    upload(&mut t, &part(&node, "denied", 1, &data), false);
    t.send(&state("denied", "failed").to_string()).unwrap();
    assert_eq!(receive(&mut t), dispatch(&node, "cancel"));
    let cancelled = part(&node, "cancel", 0, &data);
    t.send(&cancelled.to_string()).unwrap();
    assert_eq!(receive(&mut t)["type"], "cancel_task");
    t.send(&state("cancel", "cancelled").to_string()).unwrap();
    ack(&mut t, &cancelled, false);
    upload(&mut t, &part(&node, "cancel", 1, &data), false);
    t.send(&heartbeat(&auth).to_string()).unwrap();
    server.join().unwrap();
}
