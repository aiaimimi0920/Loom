fn watermark_mark(pattern: &str) -> Value {
    json!({"enabled":true,"pattern":pattern,"position":4,"angle":-30,
        "step":[240,144],"size":32,"rgb":16777215,"opacity":65})
}

#[test]
fn otter_watermark_http_exact_device_authority_and_receipt() {
    let f = Fixture::new();
    let (a, a_token) = wall_http::pair(f.port, "Same Otter");
    let (b, b_token) = wall_http::pair(f.port, "Same Otter");
    let (old, _) = wall_http::pair(f.port, "Old Otter");
    assert_ne!(a, b);
    let path = |id: &str| format!("/v1/devices/{id}/watermark");
    let get = |id: &str| wall_http::admin(f.port, "GET", &path(id), None);
    let report_path = "/v1/otter/watermark-report";
    let poll = |token: &str, body: &Value| {
        wall_http::device(f.port, token, "POST", report_path, Some(body.clone()))
    };
    let submit = |id: &str, body: &Value| {
        wall_http::admin(
            f.port,
            "POST",
            &format!("{}-requests", path(id)),
            Some(body.clone()),
        )
    };
    assert_eq!(get(&old).1["state"], "unsupported");
    assert_eq!(get("not-paired").0, 403);
    assert_eq!(
        wall_http::device(f.port, &a_token, "GET", &path(&b), None).0,
        403
    );
    let mut report = json!({"protocol":"neuro.otter.watermark.v1","receiverId":"receiver-a",
        "snapshot":{"revision":"a".repeat(64),"mark":watermark_mark("baseline")}});
    assert_eq!(
        wall_http::admin(f.port, "POST", report_path, Some(report.clone())).0,
        403
    );
    let (_, a_view) = poll(&a_token, &report);
    report["receiverId"] = json!("receiver-b");
    report["snapshot"]["revision"] = json!("b".repeat(64));
    let (_, b_view) = poll(&b_token, &report);
    assert_eq!(b_view["deviceId"], b);
    assert_ne!(a_view["receiverGeneration"], b_view["receiverGeneration"]);
    assert_eq!(get(&b).1["snapshot"]["mark"], watermark_mark("baseline"));

    let mut intent = json!({"requestId":"change-b","receiverGeneration":a_view["receiverGeneration"],
        "expectedRevision":"a".repeat(64),"mark":watermark_mark("B only {width}")});
    assert_eq!(submit(&b, &intent).0, 409);
    intent["receiverGeneration"] = b_view["receiverGeneration"].clone();
    assert_eq!(submit(&b, &intent).0, 409);
    intent["expectedRevision"] = json!("b".repeat(64));
    let mut invalid = intent.clone();
    invalid["path"] = json!("outside-profile");
    assert_eq!(submit(&b, &invalid).0, 400);
    assert_eq!(submit(&b, &intent).0, 202);
    let mut competing = intent.clone();
    competing["requestId"] = json!("competing");
    assert_eq!(
        submit(&b, &competing).1["error"]["code"],
        "watermark_request_in_flight"
    );
    assert!(
        poll(&b_token, &report).1["request"].is_null(),
        "claim does not deliver"
    );
    report["receiverGeneration"] = b_view["receiverGeneration"].clone();
    assert_eq!(poll(&a_token, &report).0, 409);
    assert_eq!(
        poll(&b_token, &report).1["request"]["requestId"],
        "change-b"
    );
    assert_eq!(get(&b).1["receipts"][0]["status"], "pending");
    report["snapshot"]["revision"] = json!("c".repeat(64));
    report["result"] =
        json!({"requestId":"change-b","status":"applied","appliedRevision":"c".repeat(64)});
    assert_eq!(
        poll(&b_token, &report).0,
        409,
        "receipt must match requested value"
    );
    report["snapshot"]["mark"] = intent["mark"].clone();
    assert_eq!(poll(&b_token, &report).0, 200);
    assert_eq!(get(&b).1["receipts"][0]["status"], "applied");
    assert_eq!(get(&a).1["snapshot"]["mark"], watermark_mark("baseline"));
    let applied = report.clone();
    report["snapshot"]["revision"] = json!("d".repeat(64));
    report["snapshot"]["mark"] = watermark_mark("Later edit");
    report["result"] = Value::Null;
    assert_eq!(poll(&b_token, &report).0, 200);
    assert_eq!(poll(&b_token, &applied).0, 200);
    assert_eq!(get(&b).1["snapshot"]["mark"], watermark_mark("Later edit"));
    assert_eq!(
        submit(&b, &competing).1["error"]["code"],
        "watermark_revision_conflict"
    );

    f.devices.lock().unwrap().revoke_device_sessions(&b);
    assert_eq!(poll(&b_token, &report).0, 401);
    assert_eq!(get(&b).1["state"], "offline");
    assert_eq!(submit(&b, &competing).0, 409);
}

#[test]
fn otter_watermark_http_keeps_per_device_requests_and_receipts_independent() {
    let f = Fixture::new();
    let desired = watermark_mark("Common export {width}");
    let mut receivers = Vec::new();
    for (receiver, baseline_revision) in [
        ("receiver-a", "a".repeat(64)),
        ("receiver-b", "b".repeat(64)),
    ] {
        let (id, token) = wall_http::pair(f.port, "Same Otter");
        let mut report = json!({
            "protocol": "neuro.otter.watermark.v1", "receiverId": receiver,
            "snapshot": {"revision": baseline_revision, "mark": watermark_mark("baseline")}
        });
        let (status, view) = wall_http::device(
            f.port,
            &token,
            "POST",
            "/v1/otter/watermark-report",
            Some(report.clone()),
        );
        assert_eq!(status, 200);
        report["receiverGeneration"] = view["receiverGeneration"].clone();
        receivers.push((format!("/v1/devices/{id}/watermark"), token, report));
    }

    let read = |path: &str| wall_http::admin(f.port, "GET", path, None).1;
    for (i, (path, _, _)) in receivers.iter().enumerate() {
        let view = read(path);
        let intent = json!({
            "requestId": format!("broadcast-{i}"), "receiverGeneration": view["receiverGeneration"],
            "expectedRevision": view["snapshot"]["revision"], "mark": desired
        });
        let (status, _) =
            wall_http::admin(f.port, "POST", &format!("{path}-requests"), Some(intent));
        assert_eq!(status, 202);
    }
    for (i, (path, token, mut report)) in receivers.into_iter().enumerate() {
        let poll = |body| {
            wall_http::device(
                f.port,
                &token,
                "POST",
                "/v1/otter/watermark-report",
                Some(body),
            )
        };
        let (_, delivery) = poll(report.clone());
        let request_id = format!("broadcast-{i}");
        assert_eq!(delivery["request"]["requestId"], request_id);
        assert_eq!(delivery["request"]["mark"], desired);
        assert_eq!(read(&path)["receipts"][0]["status"], "pending");

        let applied_revision = format!("{:064x}", i + 1);
        report["snapshot"] = json!({"revision": applied_revision, "mark": desired});
        report["result"] = json!({
            "requestId": request_id, "status": "applied", "appliedRevision": applied_revision
        });
        assert_eq!(poll(report).0, 200);
        let confirmed = read(&path);
        assert_eq!(confirmed["snapshot"]["mark"], desired);
        assert_eq!(confirmed["receipts"][0]["requestId"], request_id);
        assert_eq!(
            confirmed["receipts"][0]["appliedRevision"],
            applied_revision
        );
    }
}
