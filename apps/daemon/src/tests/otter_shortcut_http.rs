#[test]
fn otter_shortcut_http_two_devices_exact_target_readback_and_revocation() {
    let f = Fixture::new();
    let (id, token) = wall_http::pair(f.port, "Shortcut target");
    let (other, other_token) = wall_http::pair(f.port, "Shortcut bystander");
    let report = "/v1/otter/shortcut-report";
    let mut input = json!({"protocol":"neuro.otter.shortcuts.v1","receiverId":"receiver",
        "revision":0,"policy":{"bindings":[],"fullscreen":{"enabled":false,"scope":"games_only"}},
        "enabled":true,"suppressed":false,"registered":[true,true,true,false,false,false]});
    let poll = |token: &str, body: &Value| {
        wall_http::device(f.port, token, "POST", report, Some(body.clone()))
    };
    assert_eq!(
        wall_http::admin(f.port, "POST", report, Some(input.clone())).0,
        403
    );
    let (s, first) = poll(&token, &input);
    assert_eq!(s, 200, "{first}");
    assert_eq!(first["deviceId"], id);
    let (s, second) = poll(&other_token, &input);
    assert_eq!(s, 200, "{second}");
    assert_eq!(second["deviceId"], other);
    let path = format!("/v1/devices/{id}/shortcut-requests");
    let mut desired = input["policy"].clone();
    desired["bindings"] = json!([
        {"action":"capture.region","chord":null},
        {"action":"capture.freeze","chord":{"key":49,"modifiers":6}}
    ]);
    let intent = json!({"requestId":"keys-1","receiverGeneration":first["receiverGeneration"],"expectedRevision":0,"policy":desired});
    assert_eq!(
        wall_http::device(f.port, &token, "POST", &path, Some(intent.clone())).0,
        403
    );
    let submit = |b: &Value| wall_http::admin(f.port, "POST", &path, Some(b.clone()));
    let (s, q) = submit(&intent);
    assert_eq!(s, 202, "{q}");
    assert_eq!(q["status"], "pending");
    let mut conflict = intent.clone();
    conflict["policy"] = input["policy"].clone();
    assert_eq!(submit(&conflict).0, 409);
    assert!(poll(&other_token, &input).1["request"].is_null());
    input["receiverGeneration"] = first["receiverGeneration"].clone();
    assert_eq!(poll(&other_token, &input).0, 409);
    assert_eq!(poll(&token, &input).1["request"]["requestId"], "keys-1");
    input["revision"] = json!(1);
    input["registered"][0] = json!(false);
    input["result"] =
        json!({"requestId":"keys-1","status":"applied","code":"applied","appliedRevision":1});
    assert_eq!(poll(&token, &input).0, 409);
    input["policy"] = desired;
    assert_eq!(poll(&token, &input).0, 200);
    let (_, list) = wall_http::admin(f.port, "GET", "/v1/devices", None);
    let devices = list["devices"].as_array().unwrap();
    let view = |id: &str| &devices.iter().find(|v| v["id"] == id).unwrap()["shortcuts"];
    assert_eq!(view(&id)["request"]["status"], "applied");
    assert_eq!(view(&id)["registered"][0], false);
    assert_eq!(
        view(&id)["policy"]["bindings"][1]["action"],
        "capture.freeze"
    );
    assert_eq!(view(&other)["revision"], 0);
    assert_eq!(submit(&intent).1["appliedRevision"], 1);
    f.devices.lock().unwrap().revoke_device_sessions(&id);
    assert_eq!(poll(&token, &input).0, 401);
    assert_ne!(submit(&intent).0, 200);
}

#[test]
fn otter_pin_interaction_http_admin_and_device_round_trip() {
    let f = Fixture::new();
    let (id, token) = wall_http::pair(f.port, "Pin interaction target");
    let (other, other_token) = wall_http::pair(f.port, "Pin interaction bystander");
    let path = format!("/api/v1/otter/devices/{id}/pin-interaction");
    let report = "/v1/otter/pin-interaction-report";
    let poll = |token, body| wall_http::device(f.port, token, "POST", report, Some(body));
    let read = || wall_http::admin(f.port, "GET", &path, None);
    let mut r = json!({"protocol":"neuro.otter.pin-interaction.v2","receiverId":"receiver",
        "revision":0,"policy":{"doubleClickAction":"minify","forceRedaction":false},
        "supportedDoubleClickActions":["minify","copy-and-close","close","toggle-actual-size","none"]});
    assert_eq!(read().1["online"], false);
    assert_eq!(
        wall_http::admin(f.port, "POST", report, Some(r.clone())).0,
        403
    );
    assert_eq!(wall_http::device(f.port, &token, "GET", &path, None).0, 403);
    let mut old = r.clone();
    old["protocol"] = json!("neuro.otter.pin-interaction.v1");
    assert_eq!(poll(&token, old).0, 400);
    let (status, first) = poll(&token, r.clone());
    assert_eq!(status, 200, "{first}");
    assert_eq!(first["deviceId"], id);
    assert_eq!(first["protocol"], r["protocol"]);
    let intent = json!({"expectedRevision":0,"policy":{"doubleClickAction":"copy-and-close","forceRedaction":true}});
    let stale = format!("{path}?receiverGeneration={}", "0".repeat(32));
    assert_eq!(
        wall_http::admin(f.port, "PUT", &stale, Some(intent.clone())).0,
        409
    );
    let fenced = format!(
        "{path}?receiverGeneration={}",
        first["receiverGeneration"].as_str().unwrap()
    );
    for bad_policy in [
        json!({"doubleClickAction":"copy-and-close"}),
        json!({"doubleClickAction":"copy-and-close","forceRedaction":"false"}),
        json!({"doubleClickAction":"copy-and-close","forceRedaction":false,"extra":false}),
    ] {
        let body = json!({"expectedRevision":0,"policy":bad_policy});
        assert_eq!(wall_http::admin(f.port, "PUT", &fenced, Some(body)).0, 400);
        assert!(read().1["pendingRequestId"].is_null());
    }
    let (status, queued) = wall_http::admin(f.port, "PUT", &fenced, Some(intent));
    assert_eq!(status, 202, "{queued}");
    assert_eq!(queued["policy"]["forceRedaction"], false);
    let (status, second) = poll(&other_token, r.clone());
    assert_eq!(status, 200, "{second}");
    assert_eq!(second["deviceId"], other);
    assert!(second["request"].is_null());
    r["receiverGeneration"] = first["receiverGeneration"].clone();
    assert_eq!(poll(&other_token, r.clone()).0, 409);
    let request = poll(&token, r.clone()).1["request"].clone();
    assert_eq!(request["requestId"], queued["pendingRequestId"]);
    assert_eq!(request["receiverGeneration"], first["receiverGeneration"]);
    assert_eq!(request["validForMs"], 10000);
    assert_eq!(request["policy"]["forceRedaction"], true);
    r["result"] = json!({"requestId":request["requestId"],"status":"applied","code":"ok","appliedRevision":1});
    r["revision"] = json!(1);
    r["policy"] = request["policy"].clone();
    let mut wrong_policy = r.clone();
    wrong_policy["policy"]["forceRedaction"] = json!(false);
    assert_eq!(poll(&token, wrong_policy).0, 409);
    assert_eq!(read().1["pendingRequestId"], queued["pendingRequestId"]);
    assert_eq!(read().1["policy"]["forceRedaction"], false);
    let (status, settled) = poll(&token, r.clone());
    assert_eq!(status, 200, "{settled}");
    assert!(settled["request"].is_null());
    let view = read().1;
    assert_eq!(view["lastReceipt"], r["result"]);
    assert_eq!(view["policy"], r["policy"]);
    assert_eq!(view["policy"]["forceRedaction"], true);
    let other_path = format!("/api/v1/otter/devices/{other}/pin-interaction");
    assert_eq!(
        wall_http::admin(f.port, "GET", &other_path, None).1["policy"]["forceRedaction"],
        false
    );
    assert_eq!(view["revision"], 1);
    f.devices.lock().unwrap().revoke_device_sessions(&id);
    assert_eq!(poll(&token, r).0, 401);
    assert_eq!(read().1["online"], false);
}
