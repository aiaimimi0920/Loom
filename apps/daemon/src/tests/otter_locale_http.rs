fn locale_report_payload() -> Value {
    json!({
        "receiverId": "locale-process-one",
        "language": "zh-Hans",
        "revision": 0,
        "supportedLanguages": ["en", "zh-Hans"],
    })
}

#[test]
fn otter_connection_native_presence_is_scoped_to_the_reporting_device() {
    let f = Fixture::new();
    let (a, a_token) = wall_http::pair(f.port, "Same Otter");
    let (b, b_token) = wall_http::pair(f.port, "Same Otter");
    let online = |id: &str| {
        let (status, body) = wall_http::admin(f.port, "GET", "/v1/devices/hierarchy", None);
        assert_eq!(status, 200);
        body["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|host| host["hostId"] == id)
            .unwrap()["apps"][0]["connected"]
            == true
    };
    assert!(!online(&a), "session issuance alone is not Otter presence");
    assert!(!online(&b));
    let uri = "/v1/otter/locale-report";
    assert_eq!(
        wall_http::device(f.port, &a_token, "POST", uri, Some(locale_report_payload())).0,
        200
    );
    assert!(online(&a));
    assert!(
        !online(&b),
        "same-name approved device must stay independent"
    );
    assert!(!f
        .devices
        .lock()
        .unwrap()
        .connection_requests
        .values()
        .any(|r| r.device_id == a));
    assert_eq!(
        wall_http::device(
            f.port,
            &a_token,
            "POST",
            "/v1/otter/connections/disconnect",
            Some(json!({}))
        )
        .0,
        200
    );
    assert!(!online(&a));
    assert_eq!(
        wall_http::device(f.port, &a_token, "POST", uri, Some(locale_report_payload())).0,
        401
    );
    assert_eq!(
        wall_http::device(f.port, &b_token, "POST", uri, Some(locale_report_payload())).0,
        200
    );
    assert!(!online(&a));
    assert!(online(&b));
}

#[test]
fn device_hierarchy_matches_workflows_by_id_without_promoting_a_heartbeat_to_presence() {
    let f = Fixture::new();
    let (a, token) = wall_http::pair(f.port, "Twin");
    let (b, _) = wall_http::pair(f.port, "Twin");
    assert_eq!(
        wall_http::device(
            f.port,
            &token,
            "POST",
            "/v1/otter/locale-report",
            Some(locale_report_payload())
        )
        .0,
        200
    );
    f.devices
        .lock()
        .unwrap()
        .devices
        .get_mut(&b)
        .unwrap()
        .otter_connected = true;
    for (id, workflow) in [(&b, "private-b"), (&a, "visible-a")] {
        let state = json!({"executionState":"running", "workflowId":workflow, "workflowName":workflow, "nodeCount":5});
        let path = format!("/v1/otter-sync/devices/{id}/state");
        assert_eq!(wall_http::admin(f.port, "POST", &path, Some(state)).0, 200);
    }
    let heartbeat = json!({"deviceId":b});
    assert_eq!(
        wall_http::admin(f.port, "POST", "/v1/otter/relay/register", Some(heartbeat)).0,
        200
    );
    let (status, body) = wall_http::admin(f.port, "GET", "/v1/devices/hierarchy", None);
    assert_eq!(status, 200);
    assert_eq!(body["schemaVersion"], 3);
    let states = body["otterSync"]["devices"].as_array().unwrap();
    assert_eq!(states.len(), 2);
    assert_eq!(body["otterSync"]["archivedWorkflowCount"], 0);
    for (id, connected) in [(&a, true), (&b, false)] {
        let host = body["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["hostId"] == *id)
            .unwrap();
        let state = states.iter().find(|s| s["deviceId"] == *id).unwrap();
        assert!(host.get("publicKey").is_none() && host.get("sessionEpoch").is_none());
        assert_eq!(host["terminalWorkerHeartbeatObserved"], !connected);
        assert_eq!(host["terminalAgentSlotReady"], Value::Null);
        let app = &host["apps"][0];
        assert_eq!(app["connected"], connected);
        assert_eq!(app["updatedAtMs"], state["updatedAtMs"]);
        if connected {
            assert_eq!(app["activeWorkflowId"], "visible-a");
            assert_eq!(app["activeWorkflowName"], state["workflowName"]);
            assert_eq!(app["executionState"], "running");
            assert_eq!(app["nodeCount"], 5);
        } else {
            assert!(app["activeWorkflowId"].is_null() && app["activeWorkflowName"].is_null());
            assert_eq!(app["executionState"], "offline");
            assert_eq!(app["nodeCount"], 0);
        }
    }
}

#[test]
fn device_activity_index_keeps_only_latest_valid_session_per_epoch() {
    let f = Fixture::new();
    let (id, _) = wall_http::pair(f.port, "Epoch");
    let mut store = f.devices.lock().unwrap();
    let epoch = store.devices[&id].session_epoch;
    let now = unix_time_millis();
    store.sessions.retain(|_, s| s.device_id != id);
    for (key, generation, age, ttl, revoked) in [
        ("latest", epoch, 30_000, 1, false),
        ("older", epoch, 31_000, 1, false),
        ("expired", epoch, 0, 0, false),
        ("revoked", epoch, 0, 1, true),
        ("other-epoch", epoch + 1, 0, 1, false),
    ] {
        store.sessions.insert(
            key.into(),
            ActiveDeviceSession {
                device_id: id.clone(),
                last_activity_at_ms: now - age,
                expires_at_ms: now + ttl,
                session_epoch: generation,
                used_nonces: BTreeSet::new(),
                revoked: Arc::new(AtomicBool::new(revoked)),
            },
        );
    }
    let device = &store.devices[&id];
    let index = device_activity_snapshot(&store, now);
    let activity = index.get(&(id.as_str(), epoch)).copied();
    assert_eq!(activity, Some(now - 30_000));
    assert_eq!(index[&(id.as_str(), epoch + 1)], now);
    assert!(!managed_device_is_online(device, activity, now));
    assert_eq!(
        managed_device_online_state(&store, device, now),
        (false, activity)
    );
}

#[test]
fn otter_locale_http_requires_device_report_and_admin_exact_target() {
    let f = Fixture::new();
    let (id, token) = wall_http::pair(f.port, "Locale owner");
    let (_, other_token) = wall_http::pair(f.port, "Locale other");
    let report_path = "/v1/otter/locale-report";
    let body = locale_report_payload();
    assert_eq!(
        wall_http::public(f.port, "POST", report_path, Some(body.clone())).0,
        401
    );
    assert_eq!(
        wall_http::admin(f.port, "POST", report_path, Some(body.clone())).0,
        403
    );
    let mut forged = body.clone();
    forged["deviceId"] = json!(id);
    assert_eq!(
        wall_http::device(f.port, &other_token, "POST", report_path, Some(forged)).0,
        400
    );
    let (status, report) = wall_http::device(f.port, &token, "POST", report_path, Some(body));
    assert_eq!(status, 200, "expected 200 for locale report");
    assert_eq!(report["deviceId"], id);
    assert!(report["loomId"].as_str().unwrap().starts_with("loom-"));
    let generation = report["locale"]["receiverGeneration"].clone();
    let path = format!("/v1/devices/{id}/locale-requests");
    let input = json!({"requestId":"locale-request-one", "receiverGeneration":generation,
        "expectedRevision":0, "language":"en"});
    assert_eq!(
        wall_http::device(f.port, &token, "POST", &path, Some(input.clone())).0,
        403
    );
    let (status, accepted) = wall_http::admin(f.port, "POST", &path, Some(input.clone()));
    assert_eq!(status, 202, "expected 202 when queuing locale request");
    assert_eq!(accepted["locale"]["request"]["status"], "pending");
    assert_eq!(wall_http::admin(f.port, "POST", &path, Some(input)).0, 200);
    let (status, other) = wall_http::device(
        f.port,
        &other_token,
        "GET",
        "/v1/otter/connection-info",
        None,
    );
    assert_eq!(status, 200, "{other}");
    assert!(other["localeRequest"].is_null());
    let (_, own) = wall_http::device(f.port, &token, "GET", "/v1/otter/connection-info", None);
    assert_eq!(own["localeRequest"]["requestId"], "locale-request-one");
    assert_eq!(own["localeRequest"].as_object().unwrap().len(), 6);
    assert!(own["localeRequest"]["validForMs"].as_u64().unwrap() <= 15_000);
}

#[test]
fn otter_locale_http_applied_receipt_reads_back_actual_state_and_is_idempotent() {
    let f = Fixture::new();
    let (id, token) = wall_http::pair(f.port, "Locale receiver");
    let report_path = "/v1/otter/locale-report";
    let (_, claim) = wall_http::device(
        f.port,
        &token,
        "POST",
        report_path,
        Some(locale_report_payload()),
    );
    let generation = claim["locale"]["receiverGeneration"].clone();
    let path = format!("/v1/devices/{id}/locale-requests");
    let input = json!({"requestId":"locale-request-one", "receiverGeneration":generation,
        "expectedRevision":0, "language":"en"});
    assert_eq!(
        wall_http::admin(f.port, "POST", &path, Some(input.clone())).0,
        202
    );
    let mut report = locale_report_payload();
    report["receiverGeneration"] = generation;
    let (_, pending) = wall_http::device(f.port, &token, "POST", report_path, Some(report.clone()));
    assert_eq!(
        pending["locale"]["request"]["requestId"],
        "locale-request-one"
    );
    assert_eq!(pending["locale"]["request"].as_object().unwrap().len(), 6);
    report["revision"] = json!(1);
    report["language"] = json!("en");
    report["result"] = json!({"requestId":"locale-request-one", "status":"applied",
        "code":"applied", "appliedRevision":1});
    for _ in 0..2 {
        let (status, acknowledged) =
            wall_http::device(f.port, &token, "POST", report_path, Some(report.clone()));
        assert_eq!(status, 200, "expected 200 when acknowledging locale report");
        assert!(acknowledged["locale"]["request"].is_null());
    }
    let (status, retried) = wall_http::admin(f.port, "POST", &path, Some(input));
    assert_eq!(status, 200, "expected 200 for idempotent locale retry");
    assert_eq!(retried["locale"]["request"]["status"], "applied");
    let (_, devices) = wall_http::admin(f.port, "GET", "/v1/devices", None);
    let device = devices["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == id)
        .unwrap();
    assert_eq!(device["locale"]["language"], "en");
    assert_eq!(device["locale"]["revision"], 1);
    assert_eq!(device["locale"]["request"]["appliedRevision"], 1);
}

#[test]
fn otter_locale_http_revocation_clears_receiver_and_does_not_queue_offline_work() {
    let f = Fixture::new();
    let (id, token) = wall_http::pair(f.port, "Locale revoke");
    let report_path = "/v1/otter/locale-report";
    let (_, claim) = wall_http::device(
        f.port,
        &token,
        "POST",
        report_path,
        Some(locale_report_payload()),
    );
    let path = format!("/v1/devices/{id}/locale-requests");
    let input = json!({"requestId":"locale-request-one",
        "receiverGeneration":claim["locale"]["receiverGeneration"],
        "expectedRevision":0, "language":"en"});
    f.devices.lock().unwrap().revoke_device_sessions(&id);
    assert_eq!(
        wall_http::device(
            f.port,
            &token,
            "POST",
            report_path,
            Some(locale_report_payload())
        )
        .0,
        401
    );
    let (status, error) = wall_http::admin(f.port, "POST", &path, Some(input));
    assert_eq!(status, 409, "expected 409 when locale receiver is revoked");
    assert_eq!(error["error"]["code"], "locale_receiver_unavailable");
    let (_, devices) = wall_http::admin(f.port, "GET", "/v1/devices", None);
    let device = devices["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == id)
        .unwrap();
    assert!(device["locale"].is_null());
}
