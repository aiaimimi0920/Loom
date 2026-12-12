// Device registry, public pairing receipts, and session issuance handlers.

fn current_device_session(session: &ActiveDeviceSession, now: u64) -> bool {
    session.expires_at_ms > now && !session.revoked.load(Ordering::SeqCst)
}

fn managed_device_is_online(device: &ManagedDevice, activity: Option<u64>, now: u64) -> bool {
    device.is_local
        || (device.enabled
            && device.approval == "approved"
            && device.public_key.is_some()
            && activity.is_some_and(|at| now.saturating_sub(at) < 30_000))
}

// A list request sees one activity sample per identity and authorization epoch.
// Borrow only IDs, never session tokens or nonce sets.
fn device_activity_snapshot(store: &DeviceRegistryStore, now: u64) -> BTreeMap<(&str, u64), u64> {
    let mut activity = BTreeMap::new();
    for session in store
        .sessions
        .values()
        .filter(|s| current_device_session(s, now))
    {
        activity
            .entry((session.device_id.as_str(), session.session_epoch))
            .and_modify(|at: &mut u64| *at = (*at).max(session.last_activity_at_ms))
            .or_insert(session.last_activity_at_ms);
    }
    activity
}

fn managed_device_online_state(
    store: &DeviceRegistryStore,
    device: &ManagedDevice,
    now: u64,
) -> (bool, Option<u64>) {
    let activity = store
        .sessions
        .values()
        .filter(|session| {
            session.device_id == device.id
                && session.session_epoch == device.session_epoch
                && current_device_session(session, now)
        })
        .map(|session| session.last_activity_at_ms)
        .max();
    (managed_device_is_online(device, activity, now), activity)
}

fn managed_devices_response(
    device_registry: &SharedDeviceRegistryStore,
    hook_bridge: &SharedOtterBridgeRuntime,
) -> Result<(u16, String)> {
    let connected_clients = hook_bridge
        .lock()
        .map_err(|_| anyhow::anyhow!("hook bridge state is unavailable"))?
        .connected_clients
        .load(Ordering::SeqCst);
    let mut store = device_registry
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?;
    let now = unix_time_millis();
    store.expire_pending_pairings(now)?;
    let mut devices = Vec::new();
    let mut pending = Vec::new();
    let activity_by_device = device_activity_snapshot(&store, now);
    for device in store.devices.values() {
        // Online reflects recent authenticated activity, not a persisted "ever connected" flag or an unexpired credential.
        let activity = activity_by_device
            .get(&(device.id.as_str(), device.session_epoch))
            .copied();
        let online = managed_device_is_online(device, activity, now);
        let mut entry = serde_json::to_value(device)?;
        entry["online"] = json!(online);
        entry["lastSeenAt"] = json!(activity.or(device.last_seen_at));
        entry["locale"] = if device.enabled && device.approval == "approved" {
            serde_json::to_value(store.locales.view(&device.id, device.session_epoch, now))?
        } else {
            serde_json::Value::Null
        };
        entry["shortcuts"] = if device.enabled && device.approval == "approved" {
            store.shortcuts.view(&device.id, device.session_epoch, now)
        } else {
            serde_json::Value::Null
        };
        if device.approval == "pending" {
            pending.push(entry);
        } else {
            devices.push(entry);
        }
    }
    drop(store);
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct DeviceList {
        devices: Vec<Value>,
        pending: Vec<Value>,
        connected_clients: usize,
    }
    Ok((
        200,
        serde_json::to_string(&DeviceList {
            devices,
            pending,
            connected_clients,
        })?,
    ))
}

fn list_managed_devices(
    device_registry: &SharedDeviceRegistryStore,
    hook_bridge: &SharedOtterBridgeRuntime,
) -> Result<(u16, String)> {
    managed_devices_response(device_registry, hook_bridge)
}

fn pairing_receipt(
    device: &ManagedDevice,
    submitted_name: &str,
    submitted_key: &str,
) -> Result<(u16, String)> {
    // This unauthenticated response must not serialize registry records or stored
    // administrator labels. Keep Otter's two-array shape, scoped to this request.
    let entry = json!({
        "id": device.id,
        "publicKey": submitted_key,
        "name": submitted_name,
        "approval": device.approval,
        "enabled": device.enabled,
    });
    let (devices, pending) = if device.approval == "pending" {
        (Vec::new(), vec![entry])
    } else {
        (vec![entry], Vec::new())
    };
    Ok((
        200,
        serde_json::to_string(&json!({"devices": devices, "pending": pending}))?,
    ))
}

fn create_device_session_challenge(
    body: &str,
    device_registry: &SharedDeviceRegistryStore,
) -> Result<(u16, String)> {
    let input = match serde_json::from_str::<DeviceSessionChallengeRequest>(body) {
        Ok(input) => input,
        Err(error) => return invalid_request(format!("invalid device challenge payload: {error}")),
    };
    let response = device_registry
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?
        .create_session_challenge(input.device_id.trim());
    match response {
        Ok(response) => Ok((201, serde_json::to_string(&response)?)),
        Err(error) => device_auth_error_response(error),
    }
}

fn issue_device_session(
    body: &str,
    device_registry: &SharedDeviceRegistryStore,
) -> Result<(u16, String)> {
    let input = match serde_json::from_str::<DeviceSessionIssueRequest>(body) {
        Ok(input) => input,
        Err(error) => return invalid_request(format!("invalid device session payload: {error}")),
    };
    let response = device_registry
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?
        .issue_device_session(input);
    match response {
        Ok(response) => Ok((201, serde_json::to_string(&response)?)),
        Err(error) => device_auth_error_response(error),
    }
}

fn add_managed_device(
    body: &str,
    approval: &str,
    device_registry: &SharedDeviceRegistryStore,
    hook_bridge: &SharedOtterBridgeRuntime,
) -> Result<(u16, String)> {
    let input = match serde_json::from_str::<ManagedDeviceInput>(body) {
        Ok(input) => input,
        Err(error) => return invalid_request(format!("invalid device payload: {error}")),
    };
    let name = input.name.trim();
    let address = input.address.trim();
    if name.is_empty() || name.len() > 80 {
        return invalid_request("device name must contain 1 to 80 characters");
    }
    if address.is_empty() || address.len() > 240 {
        return invalid_request("device address must contain 1 to 240 characters");
    }
    if approval != "approved" && address.eq_ignore_ascii_case("otter://local") {
        return invalid_request("otter://local is reserved for local daemon registration");
    }
    let public_key = input
        .public_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned);
    if approval == "pending" && public_key.is_none() {
        return structured_error(
            400,
            json!({
                "code": "device_public_key_required",
                "message": "a device pairing request must include its Ed25519 public key",
            }),
        );
    }
    let key_fingerprint = match public_key.as_deref() {
        Some(key) => match device_public_key_fingerprint(key) {
            Ok(fingerprint) => Some(fingerprint),
            Err(error) => return device_auth_error_response(error),
        },
        None => None,
    };

    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    // Public receipts expose this identifier; do not encode creation time in it.
    let id = format!("device-{}", Uuid::new_v4());
    {
        let mut store = device_registry
            .lock()
            .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?;
        store.expire_pending_pairings(created_at)?;
        if let Some(fingerprint) = key_fingerprint.as_deref() {
            if let Some(device) = store.devices.values().find(|device| {
                device.key_fingerprint.as_deref() == Some(fingerprint)
                    && device.approval != "rejected"
            }) {
                if approval == "pending" {
                    return pairing_receipt(
                        device,
                        name,
                        public_key.as_deref().expect("pending key validated"),
                    );
                }
                return structured_error(
                    409,
                    json!({
                        "code": "device_key_already_registered",
                        "message": "this device public key is already registered",
                    }),
                );
            }
        }
        if approval == "approved"
            && address.eq_ignore_ascii_case("otter://local")
            && public_key.is_some()
        {
            let mut inactive_local_ids: Vec<(String, bool, u64, u64)> = store
                .devices
                .values()
                .filter(|device| {
                    is_explicit_local_otter(device)
                        && device.approval == "approved"
                        && !managed_device_online_state(&store, device, created_at).0
                })
                .map(|device| {
                    (
                        device.id.clone(),
                        device.enabled,
                        device.last_seen_at.unwrap_or(0),
                        device.created_at,
                    )
                })
                .collect();
            inactive_local_ids
                .sort_by(|left, right| (right.1, right.2, right.3).cmp(&(left.1, left.2, left.3)));
            if let Some((existing_id, true, _, _)) = inactive_local_ids.first().cloned() {
                let snapshot = store.devices.clone();
                if let Some(existing) = store.devices.get_mut(&existing_id) {
                    existing.name = name.to_owned();
                    existing.kind = input.kind;
                    existing.address = address.to_owned();
                    existing.public_key = public_key;
                    existing.key_fingerprint = key_fingerprint;
                    existing.last_seen_at = Some(created_at);
                    existing.session_epoch = existing.session_epoch.saturating_add(1).max(1);
                }
                let pruned_ids = store.prune_duplicate_local_otter(created_at, Some(&existing_id));
                if let Err(error) = store.persist() {
                    store.devices = snapshot;
                    return Err(error);
                }
                store.revoke_device_sessions(&existing_id);
                for dup_id in &pruned_ids {
                    store.revoke_device_sessions(dup_id);
                }
                drop(store);
                return managed_devices_response(device_registry, hook_bridge);
            }
        }
        if approval == "pending" && !store.pending_pairing_capacity_available() {
            return structured_error(
                429,
                json!({
                    "code": "device_pairing_capacity",
                    "message": "pending pairing capacity reached; retry after expiry or administrator cleanup"
                }),
            );
        }
        let snapshot = store.devices.clone();
        store.devices.insert(
            id.clone(),
            ManagedDevice {
                otter_connected: false,
                id: id.clone(),
                name: name.to_owned(),
                kind: input.kind,
                address: address.to_owned(),
                approval: approval.to_owned(),
                created_at,
                last_seen_at: if approval == "approved" {
                    Some(created_at)
                } else {
                    None
                },
                is_local: false,
                enabled: true,
                public_key: public_key.clone(),
                key_fingerprint,
                session_epoch: u64::from(approval == "approved"),
            },
        );
        let pruned_ids = if approval == "approved" && address.eq_ignore_ascii_case("otter://local")
        {
            store.prune_duplicate_local_otter(created_at, Some(&id))
        } else {
            Vec::new()
        };
        if let Err(error) = store.persist() {
            store.devices = snapshot;
            return Err(error);
        }
        for id in pruned_ids {
            store.revoke_device_sessions(&id);
        }
        if approval == "pending" {
            return pairing_receipt(
                &store.devices[&id],
                name,
                public_key.as_deref().expect("pending key validated"),
            );
        }
    }
    managed_devices_response(device_registry, hook_bridge)
}
