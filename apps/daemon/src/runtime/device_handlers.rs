// Device registry, public pairing receipts, and session issuance handlers.
fn normalize_managed_device_name(name: &str) -> String {
    name.trim().to_lowercase()
}

fn is_generic_otter_fallback_name(name: &str) -> bool {
    matches!(
        normalize_managed_device_name(name).as_str(),
        "otter native" | "otter"
    )
}

fn extract_concrete_device_host(address: &str) -> Option<String> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("otter://") || lower.starts_with("hook://") {
        return None;
    }
    let without_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.strip_prefix("wss://"))
        .or_else(|| lower.strip_prefix("ws://"))
        .unwrap_or(lower.as_str());
    let authority = without_scheme.split('/').next().unwrap_or("").trim();
    if authority.is_empty() {
        return None;
    }
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else if authority.matches(':').count() == 1 {
        authority.split(':').next().unwrap_or("")
    } else {
        authority
    };
    match host.trim() {
        "" => None,
        "127.0.0.1" | "::1" | "localhost" => Some("loopback".to_owned()),
        other => Some(other.to_owned()),
    }
}

fn concrete_hosts_conflict(left: Option<&str>, right: Option<&str>) -> bool {
    matches!((left, right), (Some(a), Some(b)) if a != b)
}

fn managed_device_activity_ms(
    store: &DeviceRegistryStore,
    device: &ManagedDevice,
    now: u64,
) -> Option<u64> {
    store
        .sessions
        .values()
        .filter(|session| {
            session.device_id == device.id
                && session.session_epoch == device.session_epoch
                && session.expires_at_ms > now
                && !session.revoked.load(Ordering::SeqCst)
        })
        .map(|session| session.last_activity_at_ms)
        .max()
}

fn managed_device_online_state(
    store: &DeviceRegistryStore,
    device: &ManagedDevice,
    now: u64,
) -> (bool, Option<u64>) {
    let activity = managed_device_activity_ms(store, device, now);
    let online = device.is_local
        || (device.enabled
            && device.approval == "approved"
            && device.public_key.is_some()
            && activity.is_some_and(|at| now.saturating_sub(at) < 30_000));
    (online, activity)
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
    for device in store.devices.values().cloned() {
        // Online reflects recent authenticated activity, not a persisted "ever connected" flag or an unexpired credential.
        let (online, activity) = managed_device_online_state(&store, &device, now);
        let mut entry = serde_json::to_value(&device)?;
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
    Ok((
        200,
        serde_json::to_string(&json!({
            "devices": devices,
            "pending": pending,
            "connectedClients": connected_clients,
        }))?,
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
                    !device.is_local
                        && device.approval == "approved"
                        && device.address.eq_ignore_ascii_case("otter://local")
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
                let referenced_ids: BTreeSet<String> = store
                    .projection_settings
                    .view()
                    .ok()
                    .into_iter()
                    .flat_map(|doc| {
                        doc.groups
                            .iter()
                            .flat_map(|g| {
                                g.members
                                    .iter()
                                    .filter(|m| m.peer_id.is_none())
                                    .map(|m| m.device_id.clone())
                            })
                            .chain(doc.rules.iter().flat_map(|r| {
                                std::iter::once(r.device_id.clone()).chain(
                                    r.whitelist
                                        .devices
                                        .iter()
                                        .chain(r.blacklist.iter())
                                        .filter(|m| m.peer_id.is_none())
                                        .map(|m| m.device_id.clone()),
                                )
                            }))
                            .collect::<Vec<_>>()
                    })
                    .collect();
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
                let pruned_ids: Vec<String> = inactive_local_ids
                    .into_iter()
                    .skip(1)
                    .map(|entry| entry.0)
                    .filter(|dup_id| !referenced_ids.contains(dup_id))
                    .collect();
                for dup_id in &pruned_ids {
                    store.devices.remove(dup_id);
                }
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
        let previous = store.devices.insert(
            id.clone(),
            ManagedDevice {
                otter_connected: false,
                id: id.clone(),
                name: name.to_owned(),
                kind: input.kind,
                address: address.to_owned(),
                approval: approval.to_owned(),
                created_at,
                last_seen_at: None,
                is_local: false,
                enabled: true,
                public_key: public_key.clone(),
                key_fingerprint,
                session_epoch: u64::from(approval == "approved"),
            },
        );
        if let Err(error) = store.persist() {
            // Roll back this identity only, not other requests from the same millisecond.
            if let Some(previous) = previous {
                store.devices.insert(id, previous);
            } else {
                store.devices.remove(&id);
            }
            return Err(error);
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
