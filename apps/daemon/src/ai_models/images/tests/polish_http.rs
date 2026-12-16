use super::*;

fn polish(caps: &Value) -> Value {
    json!({"version":1,"configId":caps["configId"],"requestId":Uuid::new_v4().to_string(),
        "redactionReviewed":false,"systemPrompt":"请优化","userPrompt":"私密样例","images":[png(5)]})
}

#[test]
fn legacy_config_is_read_but_not_republished_and_polish_model_is_checked() {
    let mut f = Fixture::new(4200);
    for model in [" leading", "trailing ", "invalid\0", &"x".repeat(257)] {
        let mut edit = f.edit();
        edit["polishModel"] = json!(model);
        assert_eq!(f.call("PUT", CONFIG, edit), Err(INVALID));
    }
    let mut update = f.edit();
    update["operations"] = json!(["edit", "mask"]);
    update["polishModel"] = json!("chosen");
    let saved = f.call("PUT", CONFIG, update).unwrap();
    assert_eq!(saved["polishModel"], "chosen");
    assert!(saved.get("operations").is_none());
    f.restart(4200);
    assert_eq!(
        f.call("GET", CAPS, Value::Null).unwrap()["polishModel"],
        "chosen"
    );
    let path = f.root.path().join("settings/ai-image-permissions.json");
    let mut doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(doc.get("operations").is_none());
    doc.as_object_mut().unwrap().remove("polishModel");
    doc["operations"] = json!(["edit"]);
    std::fs::write(&path, doc.to_string()).unwrap();
    f.restart(4200);
    let caps = f.call("GET", CAPS, Value::Null).unwrap();
    assert_eq!(caps["polishModel"], "");
    assert_eq!(caps["authorized"], true);
    assert!(caps.get("operations").is_none());
    assert!(caps.get("verifiedOperations").is_none());
    doc["unknown"] = json!(true);
    std::fs::write(&path, doc.to_string()).unwrap();
    assert!(Grant::read(f.root.path()).is_err());
}

#[test]
fn polish_validates_before_discovery() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let f = Fixture::new(listener.local_addr().unwrap().port());
    assert_eq!(f.call("POST", POLISH, Value::Null), Err(DENIED));
    let caps = f.enable();
    for (field, value) in [
        ("version", json!(2)),
        ("requestId", json!("bad")),
        ("model", json!("other")),
        ("systemPrompt", json!(" ")),
        ("userPrompt", json!("a\0")),
        ("systemPrompt", json!("a".repeat(8193))),
        ("images", json!(vec![png(1); 7])),
        ("images", json!(["not png"])),
        ("redactionReviewed", json!(null)),
    ] {
        let mut input = polish(&caps);
        input[field] = value;
        assert_eq!(f.call("POST", POLISH, input), Err(INVALID), "{field}");
    }
    f.enable();
    assert_eq!(f.call("POST", POLISH, polish(&caps)), Err(CHANGED));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn authorized_polish_probes_then_calls_chat_once() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let f = http::Daemon::start(&listener);
    let input = polish(&f.enable());
    let deadline = Instant::now() + Duration::from_secs(5);
    std::thread::scope(|s| {
        let response = s.spawn(|| f.post(POLISH, &input, 200));
        let probe = http::gateway_request(&listener, "/v1/models", deadline);
        http::reply(
            probe,
            json!({"data":[{"id":"gpt-6-astra"},{"id":"gpt-6.1-sol"}]}),
        );
        let chat = http::gateway_request(&listener, "/v1/chat/completions", deadline);
        http::reply(
            chat,
            json!({"choices":[{"message":{"role":"assistant","content":"完成"}}]}),
        );
        assert_eq!(
            response.join().unwrap(),
            json!({"version":1,"requestId":input["requestId"],"model":"gpt-6.1-sol","content":"完成"})
        );
    });
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn revoke_during_inventory_prevents_chat_even_without_images() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let f = Fixture::new(listener.local_addr().unwrap().port());
    let mut input = polish(&f.enable());
    input["images"] = json!([]);
    let deadline = Instant::now() + Duration::from_secs(5);
    std::thread::scope(|s| {
        let response = s.spawn(|| f.call("POST", POLISH, input));
        let probe = http::gateway_request(&listener, "/v1/models", deadline);
        let mut revoke = f.edit();
        revoke["enabled"] = json!(false);
        f.call("PUT", CONFIG, revoke).unwrap();
        http::reply(probe, json!({"data":["gpt-6.3-astra"]}));
        assert_eq!(response.join().unwrap(), Err(CHANGED));
    });
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
