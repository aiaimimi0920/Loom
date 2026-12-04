// Daemon-restart recovery regression tests for persisted Surface actions.

    fn assert_running_action_recovers(confirmation: bool) {
        let case = if confirmation { "confirmed" } else { "plain" };
        let root = temp_root(&format!("recover-running-{case}"));
        let digest = "7".repeat(64);
        let mut tool = surface_tool(&digest);
        tool.metadata.as_mut().expect("Surface metadata")["capabilities"]["surface"]["actions"]
            [0]["confirmation"] = json!(confirmation);
        let (tool_registry, instances, resources, hook_bridge, instance_id, attachment_id) =
            setup_action_fixture(
                &root,
                tool,
                &format!("otter-node:recover-running-{case}"),
            );
        let event = fixture_event(
            &instance_id,
            &attachment_id,
            &format!("event:recover-running-{case}"),
            json!({}),
        );
        let running = {
            let mut store = instances.lock().expect("lock Surface store");
            // A confirmed event moves to pending_events only after approval. Persisting that exact
            // post-approval shape models a daemon that exits after the worker records Running.
            let mut running = store
                .accept_event(&instance_id, event.clone())
                .expect("persist queued action");
            running.status = SurfaceActionStatus::Running;
            store
                .update_event_ack(running.clone(), false)
                .expect("persist pre-restart running ack");
            running
        };

        let (rx, _subscription) = register_otter_bridge_subscription(
            &hook_bridge.lock().expect("lock bridge").broadcast_hub,
            vec![SURFACE_EVENT_ACTION_ACK.to_owned()],
        );
        let executions = Arc::new(AtomicUsize::new(0));
        let runner_executions = Arc::clone(&executions);
        let runner: Arc<SurfaceActionRunner> = Arc::new(move |_| {
            runner_executions.fetch_add(1, Ordering::SeqCst);
            Ok(json!({
                "surfaceAction": {
                    "protocolVersion": SURFACE_PROTOCOL_VERSION,
                    "result": {
                        "outputs": {
                            "value": {"kind": "value", "value": "recovered"}
                        }
                    }
                }
            }))
        });
        let executor = SurfaceActionExecutor::new_with_runner(
            tool_registry,
            Arc::clone(&instances),
            resources,
            hook_bridge,
            runner,
            1,
            4,
        )
        .expect("start recovery executor");
        executor.recover_pending();

        let recovered = await_surface_terminal_ack(&rx, &instances, &running);
        assert_eq!(
            recovered.status,
            SurfaceActionStatus::Succeeded,
            "unexpected terminal recovery ack: {recovered:?}"
        );
        drop(executor);
        assert_eq!(executions.load(Ordering::SeqCst), 1);
        {
            let store = instances.lock().expect("lock Surface store");
            assert_eq!(
                store.event_ack(&instance_id, &event.event_id),
                Some(recovered)
            );
            assert!(store.pending_events().is_empty());
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_running_action_is_requeued_after_daemon_recovery() {
        assert_running_action_recovers(false);
    }

    #[test]
    fn an_approved_running_action_recovers_without_requesting_confirmation_again() {
        assert_running_action_recovers(true);
    }
