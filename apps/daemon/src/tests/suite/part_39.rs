// Phase 5 live input authority, ordering, capability, and revocation contracts.

#[test]
fn live_input_requires_controller_capability_and_exact_atomic_sequences() {
    let session_id = "live:phase5-input";
    let store = phase_five_store(session_id);
    let denied = store
        .forward_input(
            "device-viewer-b",
            session_id,
            phase_five_input(session_id, "device-viewer-b", 2, 1),
        )
        .expect_err("non-controller input must fail closed");
    assert_eq!(denied.code, "live_input_controller_required");

    store
        .change_controller(
            "device-viewer-a",
            session_id,
            &phase_five_lease(LiveControlLeaseAction::Acquire, 2),
        )
        .expect("acquire controller");
    let mut double_click = phase_five_input(session_id, "device-viewer-a", 3, 1);
    let LiveControlMessage::InputEvent(input) = &mut double_click.message else {
        unreachable!();
    };
    let loom_protocol::LiveInputKind::MouseButton(button) = &mut input.kind else {
        unreachable!();
    };
    button.click_count = 2;
    let denied = store
        .forward_input("device-viewer-a", session_id, double_click)
        .expect_err("source did not advertise double-click");
    assert_eq!(denied.code, "live_input_capability_unavailable");
    let accepted = store
        .forward_input(
            "device-viewer-a",
            session_id,
            phase_five_input(session_id, "device-viewer-a", 3, 1),
        )
        .expect("forward first input");
    assert!(matches!(
        accepted.message,
        LiveControlMessage::InputEvent(_)
    ));

    let duplicate = store
        .forward_input(
            "device-viewer-a",
            session_id,
            phase_five_input(session_id, "device-viewer-a", 4, 1),
        )
        .expect_err("duplicate input sequence must fail");
    assert_eq!(duplicate.code, "live_input_sequence_invalid");
    store
        .forward_input(
            "device-viewer-a",
            session_id,
            phase_five_input(session_id, "device-viewer-a", 4, 2),
        )
        .expect("failed input must not consume control sequence");
}

#[test]
fn live_input_is_reliably_visible_only_to_session_members() {
    let session_id = "live:phase5-events";
    let store = phase_five_store(session_id);
    store
        .change_controller(
            "device-viewer-a",
            session_id,
            &phase_five_lease(LiveControlLeaseAction::Acquire, 2),
        )
        .expect("acquire controller");
    store
        .forward_input(
            "device-viewer-a",
            session_id,
            phase_five_input(session_id, "device-viewer-a", 3, 1),
        )
        .expect("forward input");
    let (_, events) = store
        .wait_events_after(session_id, "device-source", 0, Duration::ZERO)
        .expect("source reads reliable events");
    assert!(events
        .iter()
        .any(|event| matches!(event.message, LiveControlMessage::InputEvent(_))));
    let denied = store
        .wait_events_after(session_id, "device-outsider", 0, Duration::ZERO)
        .expect_err("outsider must not read input events");
    assert_eq!(denied.code, "live_session_denied");
}

#[test]
fn live_controller_is_revoked_by_source_and_viewer_disconnect() {
    let session_id = "live:phase5-revoke";
    let store = phase_five_store(session_id);
    store
        .change_controller(
            "device-viewer-a",
            session_id,
            &phase_five_lease(LiveControlLeaseAction::Acquire, 2),
        )
        .expect("acquire controller");
    store
        .change_controller(
            "device-source",
            session_id,
            &phase_five_lease(LiveControlLeaseAction::Revoke, 2),
        )
        .expect("source reclaims control");
    assert!(store
        .get(session_id)
        .expect("snapshot after reclaim")
        .session
        .controller_device
        .is_none());

    store
        .change_controller(
            "device-viewer-a",
            session_id,
            &phase_five_lease(LiveControlLeaseAction::Acquire, 3),
        )
        .expect("reacquire controller");
    store
        .set_media_connected(session_id, "device-viewer-a", LiveDeviceRole::Viewer, true)
        .expect("connect viewer media");
    store
        .set_media_connected(session_id, "device-viewer-a", LiveDeviceRole::Viewer, false)
        .expect("disconnect viewer media");
    assert!(store
        .get(session_id)
        .expect("snapshot after disconnect")
        .session
        .controller_device
        .is_none());
}

#[test]
fn live_controller_lease_expiry_revokes_authority_and_emits_an_event() {
    let session_id = "live:phase5-expiry";
    let store = phase_five_store(session_id);
    store
        .change_controller(
            "device-viewer-a",
            session_id,
            &phase_five_lease(LiveControlLeaseAction::Acquire, 2),
        )
        .expect("acquire controller");
    store
        .state
        .lock()
        .expect("lock Phase 5 sessions")
        .get_mut(session_id)
        .expect("Phase 5 session")
        .controller_expires_at_ms = Some(0);

    let (_, events) = store
        .wait_events_after(session_id, "device-source", 0, Duration::ZERO)
        .expect("expire controller while reading events");
    assert!(store
        .get(session_id)
        .expect("snapshot after expiry")
        .session
        .controller_device
        .is_none());
    assert!(events.iter().any(|event| matches!(
        &event.message,
        LiveControlMessage::SessionState(state)
            if state.reason.as_deref() == Some("controller_expired")
    )));
}
