fn projection_receive_decision(
    registry: &DeviceRegistryStore,
    target: &str,
    source: &str,
    peer: Option<&str>,
) -> std::result::Result<projection_settings::Decision, ProjectionError> {
    registry.projection_settings.decision(
        target,
        &projection_settings::DeviceRef {
            device_id: source.to_owned(),
            peer_id: peer.map(str::to_owned),
        },
        None,
    ) // Official user identity is not yet available; never match a self-asserted user.
}

fn projection_receive_allowed(
    registry: &DeviceRegistryStore,
    target: &str,
    source: &str,
    peer: Option<&str>,
) -> std::result::Result<(), ProjectionError> {
    if projection_receive_decision(registry, target, source, peer)?
        == projection_settings::Decision::Reject
    {
        return Err(ProjectionError::new(403, "projection_receiver_rejected"));
    }
    Ok(())
}

fn route_projection_settings(
    request: &ParsedHttpRequest,
    registry: &SharedDeviceRegistryStore,
) -> Result<(u16, String)> {
    let result = (|| -> std::result::Result<Value, ProjectionError> {
        let mut registry = registry
            .lock()
            .map_err(|_| ProjectionError::new(503, "projection_unavailable"))?;
        match request.method.as_str() {
            "GET" => {
                let document = registry.projection_settings.view()?.clone();
                let mut referenced = BTreeSet::new();
                for group in &document.groups {
                    for member in &group.members {
                        if member.peer_id.is_none() {
                            referenced.insert(member.device_id.clone());
                        }
                    }
                }
                for rule in &document.rules {
                    referenced.insert(rule.device_id.clone());
                    for member in rule.whitelist.devices.iter().chain(rule.blacklist.iter()) {
                        if member.peer_id.is_none() {
                            referenced.insert(member.device_id.clone());
                        }
                    }
                }
                let now = unix_time_millis();
                let local_norm_name = registry
                    .devices
                    .values()
                    .find(|device| device.is_local)
                    .map(|device| normalize_managed_device_name(&device.name));
                let mut authorized: Vec<(ManagedDevice, bool, bool, u64)> = registry
                    .devices
                    .values()
                    .filter(|device| registry.authorized_keyed_device(&device.id).is_ok())
                    .map(|device| {
                        let (online, activity) =
                            managed_device_online_state(&registry, device, now);
                        let recency = activity
                            .or(device.last_seen_at)
                            .unwrap_or(device.created_at);
                        let non_generic = !is_generic_otter_fallback_name(&device.name);
                        (device.clone(), online, non_generic, recency)
                    })
                    .collect();
                authorized.sort_by(|left, right| {
                    (right.1, right.2, right.3, &left.0.id).cmp(&(
                        left.1,
                        left.2,
                        left.3,
                        &right.0.id,
                    ))
                });
                let mut local_otter_represented = false;
                let mut canonical_groups: Vec<(ManagedDeviceKind, String, Option<String>)> =
                    Vec::new();
                let mut selected_targets = Vec::new();
                for (device, _, _, _) in authorized {
                    let norm_name = normalize_managed_device_name(&device.name);
                    let host = extract_concrete_device_host(&device.address);
                    let is_local_otter = device.address.eq_ignore_ascii_case("otter://local")
                        || (local_norm_name.as_deref() == Some(norm_name.as_str())
                            && matches!(device.kind, ManagedDeviceKind::Computer)
                            && matches!(host.as_deref(), None | Some("loopback")));
                    let already_represented = if is_local_otter {
                        local_otter_represented
                    } else {
                        canonical_groups.iter().any(|(kind, name, existing_host)| {
                            std::mem::discriminant(kind) == std::mem::discriminant(&device.kind)
                                && name == &norm_name
                                && !concrete_hosts_conflict(
                                    existing_host.as_deref(),
                                    host.as_deref(),
                                )
                        })
                    };
                    if !already_represented || referenced.contains(&device.id) {
                        if !already_represented {
                            if is_local_otter {
                                local_otter_represented = true;
                            } else {
                                canonical_groups.push((device.kind.clone(), norm_name, host));
                            }
                        }
                        selected_targets.push(json!({
                            "deviceId": device.id,
                            "name": device.name,
                            "route": "shared_loom",
                            "policy": "confirm",
                        }));
                        if selected_targets.len() >= 64 {
                            break;
                        }
                    }
                }
                let mut value = json!(document);
                value["targets"] = json!(selected_targets);
                Ok(value)
            }
            "PUT" => {
                if request.body.len() > 262_144 {
                    return Err(ProjectionError::new(413, "projection_settings_capacity"));
                }
                let input: projection_settings::Update = parse_projection_body(&request.body)?;
                for rule in &input.rules {
                    registry
                        .authorized_keyed_device(&rule.device_id)
                        .map_err(|_| {
                            ProjectionError::new(400, "projection_settings_target_invalid")
                        })?;
                }
                Ok(json!(registry.projection_settings.update(input)?))
            }
            _ => Err(ProjectionError::new(
                405,
                "projection_settings_method_not_allowed",
            )),
        }
    })();
    match result {
        Ok(value) => Ok((200, serde_json::to_string(&value)?)),
        Err(error) => structured_error(
            error.status,
            json!({"code": error.code, "message": error.code}),
        ),
    }
}
