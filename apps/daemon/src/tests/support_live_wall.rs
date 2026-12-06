// Shared live-session protocol envelopes and lightweight wall/device HTTP client helpers.
fn live_start_envelope(session_id: &str) -> LiveControlEnvelope {
    let now = unix_time_millis();
    LiveControlEnvelope {
        protocol_version: loom_protocol::LIVE_PROTOCOL_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        epoch: 1,
        sequence: 1,
        message: LiveControlMessage::SessionStart(loom_protocol::LiveSessionStart {
            session: LiveScreenshotSession {
                protocol_version: loom_protocol::LIVE_PROTOCOL_VERSION.to_owned(),
                session_id: session_id.to_owned(),
                source_device_id: "device-source".to_owned(),
                source_hook_id: "otter-node:source".to_owned(),
                source_kind: loom_protocol::LiveSourceKind::Window,
                source_window_identity: loom_protocol::LiveWindowIdentity {
                    window_id: "window:fixture".to_owned(),
                    process_id: 42,
                    process_started_at_ms: Some(now.saturating_sub(1)),
                    title: Some("Live fixture".to_owned()),
                },
                source_region: loom_protocol::LiveRect {
                    x: 0,
                    y: 0,
                    width: 2,
                    height: 2,
                },
                region_anchor: loom_protocol::LiveRegionAnchor::Window,
                frame_stream: loom_protocol::LiveFrameStreamDescriptor {
                    stream_id: format!("stream:{session_id}"),
                    transport: loom_protocol::LiveMediaTransport::WebsocketBinary,
                    endpoint: Some("/v1/live/media".to_owned()),
                    codec: loom_protocol::LiveCodec::RawBgra,
                    color_space: loom_protocol::LiveColorSpace::Srgb,
                    width: 2,
                    height: 2,
                    target_fps: 12,
                    max_buffered_frames: 2,
                    keyframe_interval: 1,
                },
                interaction_capabilities: Vec::new(),
                observation_capabilities: Vec::new(),
                trigger_bindings: Vec::new(),
                viewer_devices: Vec::new(),
                controller_device: None,
                visibility_state: LiveVisibilityState::Visible,
                capture_strategy: loom_protocol::LiveCaptureStrategy::PersistentWindowWgc,
                render_preservation_strategy:
                    loom_protocol::LiveRenderPreservationStrategy::Visible,
                revision: 1,
                created_at_ms: now,
                last_seen_at_ms: now,
            },
            requested_by_device_id: "device-source".to_owned(),
            request_nonce: Uuid::new_v4().to_string(),
        }),
    }
}

fn live_viewer_envelope(session_id: &str, viewer: &str) -> LiveControlEnvelope {
    LiveControlEnvelope {
        protocol_version: loom_protocol::LIVE_PROTOCOL_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        epoch: 1,
        sequence: 1,
        message: LiveControlMessage::SessionAck(loom_protocol::LiveSessionAck {
            accepted: true,
            reason: None,
            responder_device_id: viewer.to_owned(),
        }),
    }
}

fn encoded_live_frame(id: u64) -> Vec<u8> {
    encoded_live_frame_with_payload(id, vec![id as u8; 16])
}

fn encoded_live_frame_with_payload(id: u64, payload: Vec<u8>) -> Vec<u8> {
    LiveBinaryFrame {
        epoch: 1,
        metadata: loom_protocol::LiveFrameMetadata {
            frame_id: id,
            capture_timestamp_ms: id,
            encode_timestamp_ms: id,
            width: 2,
            height: 2,
            keyframe: true,
            dropped_frames: 0,
            color_space: loom_protocol::LiveColorSpace::Srgb,
            codec: loom_protocol::LiveCodec::RawBgra,
        },
        payload,
    }
    .encode()
    .expect("encode live fixture frame")
}

fn phase_five_store(session_id: &str) -> LiveSessionStore {
    let store = LiveSessionStore::new();
    let mut start = live_start_envelope(session_id);
    let LiveControlMessage::SessionStart(message) = &mut start.message else {
        panic!("fixture must contain session_start");
    };
    message.session.interaction_capabilities = vec![
        loom_protocol::LiveInteractionCapability::PointerMove,
        loom_protocol::LiveInteractionCapability::PointerButton,
        loom_protocol::LiveInteractionCapability::Wheel,
        loom_protocol::LiveInteractionCapability::Keyboard,
        loom_protocol::LiveInteractionCapability::Cancel,
    ];
    store
        .create("device-source", start)
        .expect("create Phase 5 session");
    for viewer in ["device-viewer-a", "device-viewer-b"] {
        store
            .attach_viewer(viewer, live_viewer_envelope(session_id, viewer))
            .expect("attach Phase 5 viewer");
    }
    store
}

fn phase_five_lease(action: LiveControlLeaseAction, sequence: u64) -> LiveControlLeaseRequest {
    LiveControlLeaseRequest {
        protocol_version: loom_protocol::LIVE_PROTOCOL_VERSION.to_owned(),
        surface_instance_id: Some("surface:fixture".to_owned()),
        attachment_id: Some("attachment:fixture".to_owned()),
        action,
        sequence,
        epoch: 1,
        lease_duration_ms: Some(30_000),
    }
}

fn phase_five_input(
    session_id: &str,
    actor: &str,
    control_sequence: u64,
    input_sequence: u64,
) -> LiveControlEnvelope {
    LiveControlEnvelope {
        protocol_version: loom_protocol::LIVE_PROTOCOL_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        epoch: 1,
        sequence: control_sequence,
        message: LiveControlMessage::InputEvent(loom_protocol::LiveInputEvent {
            input_sequence,
            issued_at_ms: unix_time_millis(),
            source_device_id: actor.to_owned(),
            kind: loom_protocol::LiveInputKind::MouseButton(loom_protocol::LiveMouseButtonInput {
                button: loom_protocol::LiveMouseButton::Left,
                state: loom_protocol::LiveButtonState::Pressed,
                x: 0.5,
                y: 0.5,
                click_count: 1,
            }),
        }),
    }
}

fn phase_six_store(session_id: &str) -> LiveSessionStore {
    let store = LiveSessionStore::new();
    let mut start = live_start_envelope(session_id);
    let LiveControlMessage::SessionStart(message) = &mut start.message else {
        panic!("fixture must contain session_start");
    };
    message.session.observation_capabilities = vec![
        LiveObservationCapability::UiaTree,
        LiveObservationCapability::RangeValue,
        LiveObservationCapability::Value,
    ];
    store
        .create("device-source", start)
        .expect("create Phase 6 session");
    store
        .attach_viewer(
            "device-viewer",
            live_viewer_envelope(session_id, "device-viewer"),
        )
        .expect("attach Phase 6 viewer");
    store
}

fn phase_six_observation(
    session_id: &str,
    control_sequence: u64,
    observation_sequence: u64,
) -> LiveControlEnvelope {
    let observed_at_ms = unix_time_millis();
    LiveControlEnvelope {
        protocol_version: loom_protocol::LIVE_PROTOCOL_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        epoch: 1,
        sequence: control_sequence,
        message: LiveControlMessage::Observation(LiveObservation {
            observation_id: "uia:progress_bar:buildProgress".to_owned(),
            sequence: observation_sequence,
            state: loom_protocol::LiveObservationState::Stable,
            source: LiveObservationSource::UiAutomation,
            confidence: LiveObservationConfidence::Exact,
            observed_at_ms,
            stable_since_ms: Some(observed_at_ms),
            locator: Some(loom_protocol::LiveElementLocator {
                automation_id: Some("buildProgress".to_owned()),
                name: None,
                control_type: "ProgressBar".to_owned(),
                ancestor_path: vec!["Window:fixture".to_owned()],
                runtime_id: Some(vec![42, 7]),
            }),
            value: Some(json!({ "value": 75.0, "minimum": 0.0, "maximum": 100.0 })),
            reason: None,
        }),
    }
}

fn phase_seven_trigger_envelope(
    session_id: &str,
    revision: u64,
    rising_edge: bool,
    stable_for_ms: u32,
) -> LiveControlEnvelope {
    LiveControlEnvelope {
        protocol_version: loom_protocol::LIVE_PROTOCOL_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        epoch: 1,
        sequence: revision + 1,
        message: LiveControlMessage::TriggerCondition(LiveTriggerCondition {
            condition_id: "condition:progress-complete".to_owned(),
            revision,
            observation_id: "uia:progress_bar:buildProgress".to_owned(),
            operator: LiveConditionOperator::GreaterOrEqual,
            operand: json!({ "path": "/value", "value": 100 }),
            stable_for_ms,
            rising_edge,
            rearm: true,
            minimum_confidence: LiveObservationConfidence::Exact,
        }),
    }
}

fn phase_seven_observation(
    session_id: &str,
    sequence: u64,
    value: f64,
    stable_age_ms: u64,
) -> LiveControlEnvelope {
    let now = unix_time_millis();
    let mut envelope = phase_six_observation(session_id, sequence + 1, sequence);
    let LiveControlMessage::Observation(observation) = &mut envelope.message else {
        unreachable!();
    };
    observation.observed_at_ms = now;
    observation.stable_since_ms = Some(now.saturating_sub(stable_age_ms));
    observation.value = Some(json!({ "value": value, "minimum": 0, "maximum": 100 }));
    envelope
}

fn phase_seven_close_envelope(session_id: &str, sequence: u64) -> LiveControlEnvelope {
    LiveControlEnvelope {
        protocol_version: loom_protocol::LIVE_PROTOCOL_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        epoch: 1,
        sequence,
        message: LiveControlMessage::SessionEnd(loom_protocol::LiveSessionEnd {
            reason: loom_protocol::LiveSessionEndReason::Closed,
            ended_by_device_id: "device-source".to_owned(),
            detail: None,
        }),
    }
}

mod wall_http_client {
    use super::*;
    use ed25519_dalek::{Signer as _, SigningKey};

    pub(super) fn response(raw: String) -> (u16, Value) {
        let status = raw.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, response_json_body(&raw))
    }

    pub(super) fn admin(port: u16, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        response(http_request(
            port,
            method,
            path,
            body.as_ref().map(Value::to_string).as_deref(),
        ))
    }

    pub(super) fn public(port: u16, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        response(http_request_without_auth(
            port,
            method,
            path,
            body.as_ref().map(Value::to_string).as_deref(),
        ))
    }

    pub(super) fn device(
        port: u16,
        token: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let headers = format!(
            "Authorization: Device {token}\r\nX-Loom-Device-Nonce: {}\r\n",
            Uuid::new_v4()
        );
        response(http_request_with_extra_headers(
            port,
            method,
            path,
            body.as_ref().map(Value::to_string).as_deref(),
            &headers,
        ))
    }

    pub(super) fn pair(port: u16, name: &str) -> (String, String) {
        pair_with_key(
            port,
            name,
            &SigningKey::from_bytes(&loom_security::os_random_bytes()),
        )
    }

    pub(super) fn pair_with_key(port: u16, name: &str, key: &SigningKey) -> (String, String) {
        let (status, pending) = public(
            port,
            "POST",
            "/v1/devices/requests",
            Some(json!({
                "name": name, "kind": "computer", "address": "127.0.0.1",
                "publicKey": BASE64.encode(key.verifying_key().to_bytes()),
            })),
        );
        assert_eq!(status, 200);
        let id = pending["pending"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            admin(
                port,
                "POST",
                &format!("/v1/devices/{id}/approve"),
                Some(json!({}))
            )
            .0,
            200
        );
        let (status, session) = issue_session(port, &id, key);
        assert_eq!(status, 201);
        (id, session["token"].as_str().unwrap().to_owned())
    }

    pub(super) fn issue_session(port: u16, id: &str, key: &SigningKey) -> (u16, Value) {
        let (status, challenge) = public(
            port,
            "POST",
            "/v1/device-sessions/challenges",
            Some(json!({"deviceId": id})),
        );
        if status != 201 {
            return (status, challenge);
        }
        let nonce = Uuid::new_v4().to_string();
        let message = device_session_signature_message(
            id,
            challenge["challengeId"].as_str().unwrap(),
            challenge["challenge"].as_str().unwrap(),
            &nonce,
        );
        public(
            port,
            "POST",
            "/v1/device-sessions",
            Some(json!({
                "deviceId": id, "challengeId": challenge["challengeId"], "clientNonce": nonce,
                "signature": BASE64.encode(key.sign(message.as_bytes()).to_bytes()),
            })),
        )
    }
}
