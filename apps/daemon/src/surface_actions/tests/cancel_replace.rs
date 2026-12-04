// Timeout, explicit cancellation, and replace-latest regression tests.
const CANCEL_TEST_WAIT: Duration = Duration::from_secs(15);
const CANCEL_TEST_ACTION_TIMEOUT_MS: u64 = 30_000;

fn await_cancel_test_acks(rx: &crate::BroadcastReceiver, expected: &[(&str, SurfaceActionStatus)]) {
    let deadline = Instant::now() + CANCEL_TEST_WAIT;
    let mut pending = expected.to_vec();
    while !pending.is_empty() {
        let message = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| {
                panic!("waiting for terminal Surface acks {pending:?}: {error}")
            });
        let message: Value = serde_json::from_str(&message).expect("Surface ack JSON");
        let ack: SurfaceActionAck =
            serde_json::from_value(message["params"].clone()).expect("Surface action ack");
        if !matches!(
            ack.status,
            SurfaceActionStatus::Cancelled
                | SurfaceActionStatus::Succeeded
                | SurfaceActionStatus::Failed
        ) {
            continue;
        }
        if let Some(position) = pending.iter().position(|(id, _)| *id == ack.request_id) {
            let (_, status) = pending.swap_remove(position);
            assert_eq!(ack.status, status, "unexpected terminal ack: {ack:?}");
        }
    }
}

#[test]
fn action_timeout_is_terminal_and_late_runner_result_never_commits() {
    let root = temp_root("timeout");
    let digest = "c".repeat(64);
    let mut tool = surface_tool(&digest);
    tool.metadata.as_mut().expect("Surface metadata")["capabilities"]["surface"]["actions"][0]
        ["timeoutMs"] = json!(40);
    let (registry, instances, resources, hook_bridge, instance_id, attachment_id) =
        setup_action_fixture(&root, tool, "otter-node:timeout");
    let runner_finished = Arc::new(AtomicBool::new(false));
    let worker_finished = Arc::clone(&runner_finished);
    let runner: Arc<SurfaceActionRunner> = Arc::new(move |_| {
        std::thread::sleep(Duration::from_millis(180));
        worker_finished.store(true, Ordering::Release);
        Ok(json!({
            "surfaceAction": {
                "protocolVersion": SURFACE_PROTOCOL_VERSION,
                "result": {
                    "outputs": {"value": {"kind": "value", "value": "late"}},
                    "statePatch": {"value": "late"}
                }
            }
        }))
    });
    let executor = SurfaceActionExecutor::new_with_runner(
        registry,
        Arc::clone(&instances),
        resources,
        hook_bridge,
        runner,
        1,
        4,
    )
    .expect("start timeout executor");
    let queued = executor
        .submit(
            &instance_id,
            fixture_event(&instance_id, &attachment_id, "event:timeout", Value::Null),
        )
        .expect("queue timed action");
    let started = Instant::now();
    loop {
        let record = instances
            .lock()
            .expect("lock Surface store")
            .get(&instance_id)
            .expect("Surface instance");
        let ack = record
            .event_acks
            .values()
            .find(|ack| ack.request_id == queued.request_id)
            .expect("timed action ack");
        if ack.status == SurfaceActionStatus::Failed {
            assert_eq!(
                ack.error.as_ref().expect("timeout error").code,
                "surface_action_timeout"
            );
            assert!(record.pending_events.is_empty());
            assert!(record.latest_result.is_none());
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(1));
        drop(record);
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(220));
    assert!(runner_finished.load(Ordering::Acquire));
    let record = instances
        .lock()
        .expect("lock Surface store")
        .get(&instance_id)
        .expect("Surface instance after late result");
    assert_eq!(record.authoritative_state.get_value().unwrap()["value"], 0);
    assert!(record.latest_result.is_none());
    drop(executor);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn explicit_cancel_is_device_bound_and_stops_a_cancelable_action() {
    let root = temp_root("cancel");
    let digest = "d".repeat(64);
    let mut tool = surface_tool(&digest);
    let action = &mut tool.metadata.as_mut().expect("Surface metadata")["capabilities"]["surface"]
        ["actions"][0];
    action["cancelable"] = json!(true);
    action["timeoutMs"] = json!(CANCEL_TEST_ACTION_TIMEOUT_MS);
    let (registry, instances, resources, hook_bridge, instance_id, attachment_id) =
        setup_action_fixture(&root, tool, "otter-node:cancel");
    let (rx, _subscription) = register_otter_bridge_subscription(
        &hook_bridge.lock().expect("lock bridge").broadcast_hub,
        vec![SURFACE_EVENT_ACTION_ACK.to_owned()],
    );
    let (runner_started, started) = mpsc::channel();
    let runner: Arc<SurfaceActionRunner> = Arc::new(move |job| {
        runner_started.send(()).expect("signal runner start");
        while !job.cancellation.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(json!({
            "surfaceAction": {
                "protocolVersion": SURFACE_PROTOCOL_VERSION,
                "result": {"outputs": {"value": {"kind": "value", "value": "late"}}}
            }
        }))
    });
    let executor = SurfaceActionExecutor::new_with_runner(
        registry,
        Arc::clone(&instances),
        resources,
        hook_bridge,
        runner,
        1,
        4,
    )
    .expect("start cancellation executor");
    let queued = executor
        .submit(
            &instance_id,
            fixture_event(&instance_id, &attachment_id, "event:cancel", Value::Null),
        )
        .expect("queue cancelable action");
    started
        .recv_timeout(CANCEL_TEST_WAIT)
        .expect("cancelable runner started");
    let wrong_device = executor.cancel(SurfaceActionCancelRequest {
        protocol_version: SURFACE_PROTOCOL_VERSION.to_owned(),
        instance_id: instance_id.clone(),
        request_id: queued.request_id.clone(),
        device_id: "device:other".to_owned(),
    });
    assert!(matches!(wrong_device, Err(SurfaceStoreError::Invalid(_))));
    let requested = executor
        .cancel(SurfaceActionCancelRequest {
            protocol_version: SURFACE_PROTOCOL_VERSION.to_owned(),
            instance_id: instance_id.clone(),
            request_id: queued.request_id.clone(),
            device_id: "device-000-local".to_owned(),
        })
        .expect("cancel action from owning device");
    assert_eq!(requested.status, SurfaceActionStatus::CancelRequested);
    await_cancel_test_acks(&rx, &[(&queued.request_id, SurfaceActionStatus::Cancelled)]);
    let record = instances
        .lock()
        .expect("lock Surface store")
        .get(&instance_id)
        .expect("Surface instance");
    assert_eq!(
        record.event_acks[&queued.event_id].status,
        SurfaceActionStatus::Cancelled
    );
    assert!(record.pending_events.is_empty());
    assert!(record.latest_result.is_none());
    drop(executor);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn replace_latest_cancels_the_old_request_and_only_commits_the_new_result() {
    let root = temp_root("replace-latest");
    let digest = "e".repeat(64);
    let mut tool = surface_tool(&digest);
    let action = &mut tool.metadata.as_mut().expect("Surface metadata")["capabilities"]["surface"]
        ["actions"][0];
    action["concurrency"] = json!("replace_latest");
    action["timeoutMs"] = json!(CANCEL_TEST_ACTION_TIMEOUT_MS);
    let (registry, instances, resources, hook_bridge, instance_id, attachment_id) =
        setup_action_fixture(&root, tool, "otter-node:replace");
    let (rx, _subscription) = register_otter_bridge_subscription(
        &hook_bridge.lock().expect("lock bridge").broadcast_hub,
        vec![SURFACE_EVENT_ACTION_ACK.to_owned()],
    );
    let (first_started, started) = mpsc::channel();
    let runner: Arc<SurfaceActionRunner> = Arc::new(move |job| {
        let sequence = job
            .invocation
            .payload
            .get("sequence")
            .and_then(Value::as_u64)
            .expect("event sequence");
        if sequence == 1 {
            first_started.send(()).expect("signal first runner start");
            while !job.cancellation.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(json!({
            "surfaceAction": {
                "protocolVersion": SURFACE_PROTOCOL_VERSION,
                "result": {
                    "outputs": {"value": {"kind": "value", "value": sequence}},
                    "statePatch": {"value": sequence}
                }
            }
        }))
    });
    let executor = SurfaceActionExecutor::new_with_runner(
        registry,
        Arc::clone(&instances),
        resources,
        hook_bridge,
        runner,
        2,
        4,
    )
    .expect("start replace-latest executor");
    let first = executor
        .submit(
            &instance_id,
            fixture_event(
                &instance_id,
                &attachment_id,
                "event:replace-1",
                json!({"sequence": 1}),
            ),
        )
        .expect("queue first action");
    started
        .recv_timeout(CANCEL_TEST_WAIT)
        .expect("first runner started before replacement");
    let second = executor
        .submit(
            &instance_id,
            fixture_event(
                &instance_id,
                &attachment_id,
                "event:replace-2",
                json!({"sequence": 2}),
            ),
        )
        .expect("queue replacement action");
    await_cancel_test_acks(
        &rx,
        &[
            (&first.request_id, SurfaceActionStatus::Cancelled),
            (&second.request_id, SurfaceActionStatus::Succeeded),
        ],
    );
    let record = instances
        .lock()
        .expect("lock Surface store")
        .get(&instance_id)
        .expect("Surface instance");
    assert_eq!(
        record.event_acks[&first.event_id].status,
        SurfaceActionStatus::Cancelled
    );
    assert_eq!(
        record.event_acks[&second.event_id].status,
        SurfaceActionStatus::Succeeded
    );
    assert!(record.pending_events.is_empty());
    assert_eq!(record.authoritative_state.get_value().unwrap()["value"], 2);
    assert_eq!(
        record
            .latest_result
            .as_ref()
            .expect("latest result")
            .outputs["value"],
        loom_protocol::SurfacePortValue::Value { value: json!(2) }.into()
    );
    drop(executor);
    let _ = std::fs::remove_dir_all(root);
}
