// Registry identity -> observed connections. Names and addresses never establish host identity.

// Only the public host fields and device-bound presence leave the registry lock.
pub(crate) struct HierarchyDevice {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: ManagedDeviceKind,
    pub(crate) address: String,
    pub(crate) is_local: bool,
    pub(crate) enabled: bool,
    pub(crate) online: bool,
    pub(crate) last_seen_at: Option<u64>,
    pub(crate) activity: Option<u64>,
    pub(crate) otter_connected: Option<bool>,
}

pub(crate) fn hierarchy_devices(device_registry: &SharedDeviceRegistryStore) -> Result<Vec<HierarchyDevice>> {
    let mut store = device_registry
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?;
    let now = unix_time_millis();
    store.expire_pending_pairings(now)?;

    let activity_by_device = device_activity_snapshot(&store, now);
    let connected: BTreeSet<_> = store
        .connection_requests
        .values()
        .filter(|c| c.phase == "connected" && c.expires_at_ms > now)
        .map(|c| (c.device_id.as_str(), c.device_epoch))
        .collect();
    let mut devices = Vec::new();
    for device in store
        .devices
        .values()
        .filter(|device| device.approval == "approved")
    {
        let key = (device.id.as_str(), device.session_epoch);
        let activity = activity_by_device.get(&key).copied();
        let online = managed_device_is_online(device, activity, now);
        // Native Otter already renews a device-bound receiver lease. Use that
        // proof for presence without a second pairing request or transport.
        let reporting = store
            .locales
            .is_reporting(&device.id, device.session_epoch, now);
        let is_otter = reporting
            || device.otter_connected
            || device.address.starts_with("otter://")
            || device.address.starts_with("hook://");
        devices.push(HierarchyDevice {
            id: device.id.clone(),
            name: device.name.clone(),
            kind: device.kind,
            address: device.address.clone(),
            is_local: device.is_local,
            enabled: device.enabled,
            online,
            last_seen_at: activity.or(device.last_seen_at),
            activity,
            otter_connected: is_otter.then_some(online && (reporting || connected.contains(&key))),
        });
    }
    Ok(devices)
}

fn build_devices_hierarchy_response(
    device_registry: &SharedDeviceRegistryStore,
    _hook_bridge: &SharedOtterBridgeRuntime,
    control_plane_root: &Path,
) -> Result<(u16, String)> {
    // Never nest the sync or relay locks under the registry. The app rows and
    // the summary must describe the same sync snapshot, even during a report.
    let devices = hierarchy_devices(device_registry)?;
    let otter_sync = otter_sync::sync_summary(control_plane_root);
    let workers = terminal_relay::active_http_relay_workers(control_plane_root);
    let mut hosts = Vec::with_capacity(devices.len());
    for device in devices {
        let online = device.online;
        let apps = if let Some(otter_connected) = device.otter_connected {
            let sync = otter_sync.device(&device.id);
            let current_sync = sync.filter(|_| otter_connected);
            vec![json!({
                "appId": "otter",
                "displayName": "Otter",
                "connected": otter_connected,
                "executionState": current_sync
                    .map(|s| s.execution_state.as_str())
                    .unwrap_or(if otter_connected { "idle" } else { "offline" }),
                "activeWorkflowId": current_sync.and_then(|s| s.workflow_id.as_deref()),
                "activeWorkflowName": current_sync.and_then(|s| s.workflow_name.as_deref()),
                "nodeCount": current_sync.map(|s| s.node_count).unwrap_or(0),
                "updatedAtMs": sync.map(|s| s.updated_at_ms).or(device.activity),
            })]
        } else {
            Vec::new()
        };
        let mut host = json!({
            "identityScope": if device.is_local { "loom_installation" } else { "registry_record" },
            "kind": device.kind,
            "isLocal": device.is_local, "enabled": device.enabled, "online": online,
            "lastSeenAt": device.last_seen_at,
            // A TTL heartbeat has no authorization epoch or resource-availability proof.
            "terminalAgentSlotReady": Value::Null,
            "terminalWorkerHeartbeatObserved": workers.contains(&device.id),
            "connections": [{
                "kind": if device.is_local { "local" } else { "device_session" },
                "state": if online { "active" } else { "offline" },
                "online": online,
            }],
        });
        host["hostId"] = Value::String(device.id);
        host["name"] = Value::String(device.name);
        host["address"] = Value::String(device.address);
        host["apps"] = Value::Array(apps);
        hosts.push(host);
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Hierarchy {
        schema_version: u8,
        model: &'static str,
        hosts: Vec<Value>,
        otter_sync: otter_sync::SyncSummary,
    }
    Ok((
        200,
        serde_json::to_string(&Hierarchy {
            schema_version: 3,
            model: "host_to_apps",
            hosts,
            otter_sync,
        })?,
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
