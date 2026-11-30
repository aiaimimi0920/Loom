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
    desired["bindings"] = json!([{"action":"capture.region","chord":null}]);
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
    assert_eq!(view(&other)["revision"], 0);
    assert_eq!(submit(&intent).1["appliedRevision"], 1);
    f.devices.lock().unwrap().revoke_device_sessions(&id);
    assert_eq!(poll(&token, &input).0, 401);
    assert_ne!(submit(&intent).0, 200);
}
