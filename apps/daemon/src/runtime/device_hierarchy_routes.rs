// Registry identity -> observed connections. Names and addresses never establish host identity.

fn build_devices_hierarchy_response(
    device_registry: &SharedDeviceRegistryStore,
    hook_bridge: &SharedOtterBridgeRuntime,
    control_plane_root: &Path,
) -> Result<(u16, String)> {
    let _ = hook_bridge; // A global socket count cannot establish a per-device application session.
    let mut store = device_registry
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?;
    let now = unix_time_millis();
    store.expire_pending_pairings(now)?;

    let mut hosts = Vec::new();
    for device in store
        .devices
        .values()
        .filter(|device| device.approval == "approved")
    {
        let (online, activity) = managed_device_online_state(&store, device, now);
        // Native Otter already renews a device-bound receiver lease. Use that
        // proof for presence without a second pairing request or transport.
        let reporting = store
            .locales
            .is_reporting(&device.id, device.session_epoch, now);
        let otter_connected = online
            && (reporting
                || store.connection_requests.values().any(|connection| {
                    connection.device_id == device.id
                        && connection.phase == "connected"
                        && connection.device_epoch == device.session_epoch
                        && connection.expires_at_ms > now
                }));
        let sync = otter_sync::device_sync_state(control_plane_root, &device.id);
        let current_sync = sync.as_ref().filter(|_| otter_connected);
        let is_otter = reporting
            || device.otter_connected
            || device.address.starts_with("otter://")
            || device.address.starts_with("hook://");
        let apps: Vec<Value> = if is_otter {
            vec![json!({
                "appId": "otter",
                "displayName": "Otter",
                "connected": otter_connected,
                "executionState": current_sync
                    .map(|s| s.execution_state.as_str())
                    .unwrap_or(if otter_connected { "idle" } else { "offline" }),
                "activeWorkflowId": current_sync.and_then(|s| s.workflow_id.clone()),
                "activeWorkflowName": current_sync.and_then(|s| s.workflow_name.clone()),
                "nodeCount": current_sync.map(|s| s.node_count).unwrap_or(0),
                "updatedAtMs": sync.as_ref().map(|s| s.updated_at_ms).or(activity),
            })]
        } else {
            Vec::new()
        };
        let channel = json!({
            "kind": if device.is_local { "local" } else { "device_session" },
            "state": if online { "active" } else { "offline" },
            "online": online,
        });
        hosts.push(json!({
            "hostId": device.id,
            "identityScope": if device.is_local { "loom_installation" } else { "registry_record" },
            "name": device.name, "kind": device.kind, "address": device.address,
            "isLocal": device.is_local, "enabled": device.enabled, "online": online,
            "lastSeenAt": activity.or(device.last_seen_at),
            // A TTL heartbeat has no authorization epoch or resource-availability proof.
            "terminalAgentSlotReady": Value::Null,
            "terminalWorkerHeartbeatObserved": terminal_relay::has_active_http_relay_worker(
                control_plane_root, Some(&device.id)),
            "apps": apps, "connections": [channel],
        }));
    }

    drop(store);
    let sync_summary = otter_sync::summary_snapshot(control_plane_root);
    Ok((
        200,
        serde_json::to_string(&json!({
            "schemaVersion": 3,
            "model": "host_to_apps",
            "hosts": hosts,
            "otterSync": sync_summary,
        }))?,
    ))
}

fn route_cloud_relay_mcp_dispatch(
    runtime: &DaemonRuntime,
    request: &ParsedHttpRequest,
) -> Option<Result<(u16, String)>> {
    let route_path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    if request.method != "POST" || route_path != "/v1/cloud-relay/mcp" {
        return None;
    }
    let cfg = cloud_relay::load_config(&runtime.control_plane_root);
    if !cfg.enabled || !cfg.expose_mcp {
        return Some(structured_error(
            409,
            json!({
                "code": "cloud_relay_mcp_disabled",
                "message": "Cloud Relay MCP exposure is disabled on this Loom hub"
            }),
        ));
    }
    let status = cloud_relay::status_value(&runtime.control_plane_root);
    if status.get("signedIn").and_then(Value::as_bool) != Some(true) {
        return Some(structured_error(
            401,
            json!({
                "code": "cloud_relay_naccount_required",
                "message": "Cloud Relay MCP requires signed-in NAccount state"
            }),
        ));
    }
    let Some(bearer) = request.authorization_credential("Bearer") else {
        return Some(structured_error(
            401,
            json!({ "code": "missing_mcp_share_token" }),
        ));
    };
    let Some(grant) =
        mcp_share_tokens::authenticate_share_token(&runtime.control_plane_root, bearer)
    else {
        return Some(structured_error(
            401,
            json!({ "code": "invalid_mcp_share_token" }),
        ));
    };
    Some(dispatch_mcp_share_jsonrpc(runtime, &grant, &request.body))
}
