use super::*;
use crate::ai_gateway::{build_ai_gateway, AiGatewayConfig, AiGatewayEndpointConfig};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::io::Write;
use std::net::TcpListener;
use std::sync::Arc;

mod http;
mod output;
mod polish_http;

struct Fixture {
    gateway: SharedAiGateway,
    devices: SharedDeviceRegistryStore,
    root: tempfile::TempDir,
}

impl Fixture {
    fn new(port: u16) -> Self {
        let root = tempfile::tempdir().unwrap();
        let devices = crate::DeviceRegistryStore::new(
            root.path().join("devices.json"),
            "127.0.0.1:0".parse().unwrap(),
        )
        .unwrap();
        let gateway = build_ai_gateway(
            AiGatewayConfig::Gateway(AiGatewayEndpointConfig {
                base_url: format!("http://127.0.0.1:{port}"),
                auth_token: Some("fixture-bearer".into()),
                default_model: Some("chat-only".into()),
                timeout: Duration::from_secs(3),
            }),
            Some(root.path()),
        )
        .unwrap();
        Self {
            gateway,
            devices: Arc::new(Mutex::new(devices)),
            root,
        }
    }

    fn call(&self, method: &str, path: &str, payload: Value) -> Checked<Value> {
        let req = ParsedHttpRequest {
            method: method.to_owned(),
            path: path.to_owned(),
            body: payload.to_string(),
            headers: vec![("Authorization".into(), "Bearer test-session".into())],
        };
        let body = handle(&req, None, true, &self.gateway, &self.devices)?;
        Ok(serde_json::from_str(&body).unwrap())
    }

    fn edit(&self) -> Value {
        let config = self.call("GET", CONFIG, Value::Null).unwrap();
        json!({"expectedConfigId":config["configId"],"enabled":true,"allowLocalAdmin":true,
            "allowedDeviceIds":[],"channel":"gateway1","model":"fixture","timeoutSeconds":5})
    }

    fn enable(&self) -> Value {
        self.call("PUT", CONFIG, self.edit()).unwrap();
        self.call("GET", CAPS, Value::Null).unwrap()
    }

    fn restart(&mut self, port: u16) {
        self.gateway = build_ai_gateway(
            AiGatewayConfig::Gateway(AiGatewayEndpointConfig {
                base_url: format!("http://127.0.0.1:{port}"),
                auth_token: None,
                default_model: None,
                timeout: Duration::from_secs(3),
            }),
            Some(self.root.path()),
        )
        .unwrap();
    }

    fn set_origin(&self, channel: &str, port: u16) {
        // An explicit chat model prevents Gateway 2's optional network discovery.
        let update = json!({"enabled":true, "baseUrl":format!("http://127.0.0.1:{port}"),
            "defaultModel":"chat-only"});
        if channel == "gateway1" {
            self.gateway
                .update_config(serde_json::from_value(update).unwrap(), self.root.path())
                .unwrap();
        } else {
            self.gateway
                .model_center()
                .unwrap()
                .update_secondary_gateway(update)
                .unwrap();
        }
    }
}

fn png(color: u8) -> String {
    let mut bytes = vec![];
    PngEncoder::new(&mut bytes)
        .write_image(
            &[color, 2, 3, 255, 1, 2, 3, 255],
            2,
            1,
            ExtendedColorType::Rgba8,
        )
        .unwrap();
    STANDARD.encode(bytes)
}

fn sample(caps: &Value) -> Value {
    json!({"version":1,"requestId":Uuid::new_v4().to_string(),"configId":caps["configId"],
        "model":"fixture","prompt":"私密样例","image":png(1),
        "references":[],"redactionReviewed":false})
}

#[test]
fn same_origin_credential_change_invalidates_pending_image_submissions() {
    let f = Fixture::new(4200);
    let caps = f.enable();
    let update = json!({"enabled":true, "baseUrl":"http://127.0.0.1:4200",
        "authToken":"rotated-fixture","defaultModel":"chat-only"});
    f.gateway
        .update_config(serde_json::from_value(update).unwrap(), f.root.path())
        .unwrap();
    let current = f.call("GET", CAPS, Value::Null).unwrap();
    assert_eq!(current["authorized"], true);
    assert_ne!(caps["configId"], current["configId"]);
    assert_eq!(f.call("POST", SUBMIT, sample(&caps)), Err(CHANGED));
}

#[test]
fn chat_credentials_never_grant_images_and_stale_settings_cannot_restore_revoked_access() {
    let f = Fixture::new(4200);
    assert_eq!(admit_upload(&f.gateway, None), Err(DENIED));
    let caps = f.call("GET", CAPS, Value::Null).unwrap();
    assert_eq!(caps["authorized"], false);
    assert!(caps.get("operations").is_none());
    assert_eq!(f.call("POST", SUBMIT, sample(&caps)), Err(DENIED));
    let stale = f.edit();
    let caps = f.enable();
    assert_eq!(caps["verification"], "unverified");
    assert_eq!(caps["polishModel"], "");
    assert!(caps.get("devices").is_none());
    assert_eq!(admit_upload(&f.gateway, None), Ok(()));
    let mut revoke = f.edit();
    revoke["enabled"] = json!(false);
    let saved = f.call("PUT", CONFIG, revoke).unwrap();
    assert_eq!(saved["allowLocalAdmin"], false);
    assert_eq!(f.call("PUT", CONFIG, stale), Err(CHANGED));
    assert_eq!(admit_upload(&f.gateway, None), Err(DENIED));
    let persisted =
        std::fs::read_to_string(f.root.path().join("settings/ai-image-permissions.json")).unwrap();
    assert!(!persisted.contains("fixture-bearer"));
    assert!(!Grant::read(f.root.path()).unwrap().enabled);
}

#[test]
fn device_grants_bind_the_public_key_and_session_epoch_not_just_the_display_id() {
    let f = Fixture::new(4200);
    let id = "test-otter".to_owned();
    let mut device = ManagedDevice {
        id: id.clone(),
        otter_connected: true,
        name: "fixture".into(),
        address: "127.0.0.1".into(),
        kind: crate::ManagedDeviceKind::Computer,
        enabled: true,
        approval: "approved".into(),
        is_local: false,
        public_key: Some(STANDARD.encode([1u8; 32])),
        key_fingerprint: None,
        created_at: 0,
        last_seen_at: None,
        session_epoch: 1,
    };
    f.devices
        .lock()
        .unwrap()
        .devices
        .insert(id.clone(), device.clone());
    let mut edit = f.edit();
    edit["allowLocalAdmin"] = json!(false);
    edit["allowedDeviceIds"] = json!([id]);
    f.call("PUT", CONFIG, edit).unwrap();
    assert_eq!(admit_upload(&f.gateway, None), Err(DENIED));
    assert_eq!(admit_upload(&f.gateway, Some(&device)), Ok(()));
    let stale = f.edit();
    device.session_epoch += 1;
    assert_eq!(admit_upload(&f.gateway, Some(&device)), Err(DENIED));
    device.session_epoch -= 1;
    device.public_key = Some(STANDARD.encode([2u8; 32]));
    assert_eq!(admit_upload(&f.gateway, Some(&device)), Err(DENIED));
    f.devices.lock().unwrap().devices.insert(id, device);
    assert_eq!(f.call("PUT", CONFIG, stale), Err(CHANGED));
    let current = f.call("GET", CONFIG, Value::Null).unwrap();
    assert_eq!(current["allowedDeviceIds"], json!([]));
}

#[test]
fn gateway_error_bodies_never_enter_a_task_receipt() {
    for (status, code) in [
        (401, "image_gateway_unauthenticated"),
        (403, "image_gateway_forbidden"),
        (429, "image_gateway_rate_limited"),
        (503, "image_gateway_unavailable"),
        (504, "image_timeout"),
    ] {
        let error = GatewayError::HttpStatus {
            status,
            code: Some("private".into()),
            message: "private prompt".into(),
        };
        assert_eq!(upstream(error).1, code);
    }
}

#[test]
fn gateway_replacement_invalidates_upload_and_reveals_no_credentials() {
    let f = Fixture::new(4200);
    let caps = f.enable();
    let stale = f.edit();
    let change =
        serde_json::from_value(json!({"enabled":true,"baseUrl":"http://127.0.0.1:4201"})).unwrap();
    f.gateway.update_config(change, f.root.path()).unwrap();
    let current = f.call("GET", CONFIG, Value::Null).unwrap();
    assert_eq!(current["enabled"], false);
    assert_eq!(current["granted"], true);
    assert_eq!(current["reason"], "gateway_changed");
    assert!(!current.to_string().contains("fixture-bearer"));
    assert_eq!(f.call("PUT", CONFIG, stale), Err(CHANGED));
    assert_eq!(
        f.call("POST", SUBMIT, sample(&caps)),
        Err((403, "gateway_changed"))
    );
}

#[test]
fn gateway_round_trip_requires_fresh_image_consent_even_after_restart() {
    for channel in ["gateway1", "gateway2"] {
        let mut f = Fixture::new(4200);
        f.set_origin(channel, 4200);
        let consent = |f: &Fixture| {
            let mut update = f.edit();
            update["channel"] = json!(channel);
            update
        };
        f.call("PUT", CONFIG, consent(&f)).unwrap();
        let accepted = f.call("GET", CAPS, Value::Null).unwrap();
        let stale = consent(&f);
        f.set_origin(channel, 4200);
        assert_eq!(
            f.call("GET", CAPS, Value::Null).unwrap(),
            accepted,
            "{channel}"
        );
        f.set_origin(channel, 4201);
        assert_eq!(admit_upload(&f.gateway, None), Err(DENIED), "{channel}");
        f.set_origin(channel, 4200);
        assert_eq!(f.call("PUT", CONFIG, stale), Err(CHANGED), "{channel}");
        for restart in [false, true] {
            if restart {
                f.restart(4200);
            }
            let denied = f.call("GET", CAPS, Value::Null).unwrap();
            assert_ne!(denied["configId"], accepted["configId"], "{channel}");
            assert_eq!(denied["authorized"], false, "{channel}");
            assert_eq!(denied["reason"], "gateway_changed", "{channel}");
            assert!(denied.get("operations").is_none());
            assert_eq!(admit_upload(&f.gateway, None), Err(DENIED), "{channel}");
            assert_eq!(
                f.call("POST", SUBMIT, sample(&accepted)),
                Err((403, "gateway_changed"))
            );
        }
        let renewed = f.call("PUT", CONFIG, consent(&f)).unwrap();
        assert_eq!(renewed["enabled"], true, "{channel}");
        assert_eq!(admit_upload(&f.gateway, None), Ok(()), "{channel}");
        f.restart(4200);
        assert_eq!(admit_upload(&f.gateway, None), Ok(()), "{channel}");
    }
}

#[test]
fn startup_origin_change_also_persists_suspension_for_environment_only_gateway() {
    let mut f = Fixture::new(4200);
    f.enable();
    f.restart(4201);
    f.restart(4200);
    assert_eq!(admit_upload(&f.gateway, None), Err(DENIED));
    let caps = f.call("GET", CAPS, Value::Null).unwrap();
    assert_eq!(caps["reason"], "gateway_changed");
    assert_eq!(caps["authorized"], false);
}

#[test]
fn other_slot_round_trip_invalidates_stale_management_without_revoking_selected_origin() {
    let f = Fixture::new(4200);
    f.set_origin("gateway2", 4210);
    f.enable();
    let mut stale = f.edit();
    stale["channel"] = json!("gateway2");
    f.set_origin("gateway2", 4211);
    f.set_origin("gateway2", 4210);
    assert_eq!(f.call("PUT", CONFIG, stale), Err(CHANGED));
    assert_eq!(admit_upload(&f.gateway, None), Ok(()));
    assert_eq!(
        f.call("GET", CAPS, Value::Null).unwrap()["channel"],
        "gateway1"
    );
}

#[test]
fn malformed_data_and_legacy_operations_are_rejected_before_enqueue() {
    let f = Fixture::new(4200);
    let caps = f.enable();
    for (field, bad, reason) in [
        ("operation", json!("layers"), INVALID),
        ("operation", json!("unknown"), INVALID),
        ("model", json!("another-model"), CHANGED),
        ("image", json!("file:///private.png"), INVALID),
        ("imageSize", json!("8K"), INVALID),
        ("aspectRatio", json!("3:7"), INVALID),
        ("background", json!("invalid"), INVALID),
        ("references", json!(vec![""; 5]), INVALID),
        ("prompt", json!("a".repeat(4097)), INVALID),
        ("requestId", json!("untrusted"), INVALID),
        ("configId", json!("other"), CHANGED),
        ("authToken", json!("not a valid option"), INVALID),
    ] {
        let mut input = sample(&caps);
        input[field] = bad;
        assert_eq!(f.call("POST", SUBMIT, input), Err(reason), "{field}");
    }
    let grant = f.gateway.model_center().unwrap().images.grant().unwrap();
    let mut valid = sample(&caps);
    valid["references"] = json!([png(3)]);
    valid["imageSize"] = json!("2K");
    valid["aspectRatio"] = json!("3:2");
    valid["background"] = json!("transparent");
    let request = wire::decode(
        &valid.to_string(),
        &grant,
        caps["configId"].as_str().unwrap(),
        |_| Ok(()),
    )
    .unwrap()
    .request;
    assert_eq!(
        jobs::inventory(&json!({"data":[{"id":"other"}]}), &request),
        Err((502, "image_model_missing"))
    );
    assert_eq!(request.image_size.as_deref(), Some("2K"));
    assert_eq!(request.background.as_deref(), Some("transparent"));
    assert_eq!(request.aspect_ratio.as_deref(), Some("3:2"));
    for key in ["data", "models"] {
        let models = json!({(key):[{"id":"fixture","image_edit_v1":{"max_references":0}}]});
        assert_eq!(
            jobs::inventory(&models, &request),
            Err((422, "image_reference_limit"))
        );
    }
    assert!(jobs::inventory(
        &json!({"data":[{"id":"fixture","image_edit_v1":{"max_references":1}}]}),
        &request
    )
    .is_ok());
}

#[test]
fn large_body_exception_is_exactly_the_image_upload_routes() {
    let length = crate::MAX_HTTP_BODY_BYTES + 1;
    for (method, path, too_large) in [
        ("POST", SUBMIT, false),
        ("POST", POLISH, false),
        ("PUT", POLISH, true),
        ("POST", "/v1/ai/images/polish?bypass=1", true),
        ("PUT", SUBMIT, true),
        ("POST", POLL, true),
        ("POST", "/v1/ai/images/submit?bypass=1", true),
        ("POST", "/v1/ai/chat/completions", true),
    ] {
        let head = format!("{method} {path} HTTP/1.1\r\nContent-Length: {length}\r\n\r\n");
        assert_eq!(
            crate::request_exceeds_size_limit(head.as_bytes()),
            too_large,
            "{method} {path}"
        );
    }
    let head = format!(
        "POST {SUBMIT} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        MAX_BODY + 1
    );
    assert!(crate::request_exceeds_size_limit(head.as_bytes()));
}

#[test]
fn authorized_trial_probes_then_sends_once_and_polling_recovers_the_same_result() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let f = http::Daemon::start(&listener);
    let caps = f.enable();
    let request = sample(&caps);
    let query = json!({"version":1,"requestId":request["requestId"]});
    let accepted = f.post(SUBMIT, &request, 200);
    assert_eq!(accepted["state"], "queued");
    let mut changed = request.clone();
    changed["prompt"] = json!("other");
    assert_eq!(
        f.post(SUBMIT, &changed, 409)["error"]["code"],
        "image_request_conflict"
    );
    let duplicate = f.post(SUBMIT, &request, 200);
    assert_eq!(duplicate["requestId"], request["requestId"]);
    let deadline = complete_edit(
        &listener,
        json!({"model":"fixture","data":[{
            "b64_json":png(9),"order":0,"mime_type":"image/png"
        }]}),
    );
    let response = loop {
        let response = f.post(POLL, &query, 200);
        if response["state"] != "running" {
            break response;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    };
    assert_eq!(response["state"], "succeeded", "{response}");
    assert_eq!(response["result"]["model"], "fixture");
    let output = &response["result"]["images"][0];
    assert_eq!(output["png"], png(9));
    assert_eq!(
        output["sha256"],
        crate::sha256_bytes(&STANDARD.decode(png(9)).unwrap())
    );
    assert_eq!(f.post(SUBMIT, &request, 200), response);
    assert_eq!(f.post(CANCEL, &query, 200)["state"], "cancelled");
    assert!(f.post(POLL, &query, 200).get("result").is_none());
    assert!(f.get(CAPS).get("verifiedOperations").is_none());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

fn complete_edit(listener: &TcpListener, result: Value) -> Instant {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    for (path, body) in [
        ("/v1/models", json!({"data":[{"id":"fixture"}]})),
        ("/v1/images/edits", result),
    ] {
        let stream = http::gateway_request(listener, path, deadline);
        http::reply(stream, body);
    }
    deadline
}

#[test]
fn completed_poll_and_submit_share_storage_until_cancel() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let f = Fixture::new(listener.local_addr().unwrap().port());
    let request = sample(&f.enable());
    let query = json!({"version":1,"requestId":request["requestId"]});
    let post = |path: &str, data: &Value| {
        let req = ParsedHttpRequest {
            method: "POST".into(),
            path: path.into(),
            body: data.to_string(),
            headers: vec![("Authorization".into(), "Bearer test-session".into())],
        };
        let (status, body) = route(&req, None, "test-session", &f.gateway, &f.devices)
            .unwrap()
            .unwrap();
        assert_eq!(status, 200);
        body
    };
    drop(post(SUBMIT, &request));
    let deadline = complete_edit(&listener, http::jpeg_response());
    let retained = loop {
        let body = post(POLL, &query);
        let value: Value = serde_json::from_str(&body).unwrap();
        if value["state"] != "running" {
            assert_eq!(value["state"], "succeeded");
            assert_eq!(value["result"]["model"], "fixture");
            let image = &value["result"]["images"][0];
            assert_eq!(image["order"], 0);
            let bytes = STANDARD.decode(image["png"].as_str().unwrap()).unwrap();
            assert_eq!(
                image::guess_format(&bytes).unwrap(),
                image::ImageFormat::Png
            );
            let pixels = image::load_from_memory(&bytes).unwrap();
            assert_eq!((pixels.width(), pixels.height()), (2, 1));
            break body;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    };
    assert!(Arc::ptr_eq(&retained, &post(POLL, &query)));
    assert!(Arc::ptr_eq(&retained, &post(SUBMIT, &request)));
    drop(post(CANCEL, &query));
    assert_eq!(Arc::strong_count(&retained), 1);
    let current: Value = serde_json::from_str(&post(POLL, &query)).unwrap();
    assert_eq!(current["state"], "cancelled");
    assert!(current.get("result").is_none());
}
