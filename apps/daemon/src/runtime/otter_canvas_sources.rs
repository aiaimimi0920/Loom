// Otter session path resolution plus live canvas target discovery across devices, displays, groups, and virtual walls.

fn otter_session_path() -> PathBuf {
    if let Some(path) = loom_local_channel::brand_env::var_os("LOOM_HOOK_SESSION_PATH") {
        let path = PathBuf::from(path);
        if !path.as_os_str().is_empty() {
            return path;
        }
    }
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    if let Some(dir) = loom_local_channel::brand_env::var_os("LOOM_HOOK_APPDATA_DIR") {
        let dir = PathBuf::from(dir);
        if !dir.as_os_str().is_empty() {
            let workspace = dir.join("workspace.json");
            return if workspace.is_file() {
                workspace
            } else {
                dir.join("session.json")
            };
        }
    }
    let local_appdata = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let native_profile = std::env::var_os("OTTER_NATIVE_PROFILE_DIR").map(PathBuf::from);
    resolve_otter_session_path_with_local(
        &appdata,
        local_appdata.as_deref(),
        native_profile.as_deref(),
    )
}

#[cfg_attr(not(test), allow(dead_code))]
fn resolve_otter_session_path(appdata: &Path) -> PathBuf {
    resolve_otter_session_path_with_local(appdata, None, None)
}

fn resolve_otter_session_path_with_local(
    appdata: &Path,
    local_appdata: Option<&Path>,
    native_profile: Option<&Path>,
) -> PathBuf {
    if let Some(profile) = native_profile.filter(|path| !path.as_os_str().is_empty()) {
        return profile.join("workspace.json");
    }
    let legacy = appdata.join("com.yamiyu.hook").join("session.json");
    let same_profile_root = |local: &Path| {
        appdata
            .parent()
            .zip(local.parent())
            .is_some_and(|(left, right)| left == right)
    };
    let Some(native) = local_appdata
        .filter(|path| !path.as_os_str().is_empty() && same_profile_root(path))
        .map(|local| local.join("OtterNative").join("workspace.json"))
    else {
        return legacy;
    };
    let native_mtime = fs::metadata(&native).and_then(|meta| meta.modified()).ok();
    let legacy_mtime = fs::metadata(&legacy).and_then(|meta| meta.modified()).ok();
    match (native_mtime, legacy_mtime) {
        (Some(n_time), Some(l_time)) => {
            if n_time >= l_time {
                native
            } else {
                legacy
            }
        }
        (Some(_), None) => native,
        (None, Some(_)) => legacy,
        (None, None) => native,
    }
}

#[derive(Clone)]
struct LogicalCanvasDevice {
    id: String,
    name: String,
    is_local: bool,
    online: bool,
    local_alias_ids: Vec<String>,
}

impl LogicalCanvasDevice {
    fn matches_id(&self, id: &str) -> bool {
        self.id == id || self.local_alias_ids.iter().any(|alias| alias == id)
    }
}

fn collect_logical_canvas_devices(
    device_registry: &SharedDeviceRegistryStore,
) -> Result<Vec<LogicalCanvasDevice>> {
    let store = device_registry
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?;
    let now = unix_time_millis();
    let local_host = store.devices.values().find(|device| device.is_local);
    let local_name = local_host
        .map(|device| device.name.trim().to_owned())
        .unwrap_or_else(|| "Local Host".to_owned());
    let mut local_group = LogicalCanvasDevice {
        id: wall_store::LOCAL_HOST_DEVICE_ID.to_owned(),
        name: local_name,
        is_local: true,
        online: true,
        local_alias_ids: Vec::new(),
    };
    let mut remote_groups: Vec<LogicalCanvasDevice> = Vec::new();
    let activity = device_activity_snapshot(&store, now);

    for device in store.devices.values() {
        if device.is_local || device.approval != "approved" || !device.enabled {
            continue;
        }
        if is_explicit_local_otter(device) {
            local_group.local_alias_ids.push(device.id.clone());
            continue;
        }
        let latest = activity
            .get(&(device.id.as_str(), device.session_epoch))
            .copied();
        let online = managed_device_is_online(device, latest, now);
        remote_groups.push(LogicalCanvasDevice {
            id: device.id.clone(),
            name: device.name.trim().to_owned(),
            is_local: false,
            online,
            local_alias_ids: Vec::new(),
        });
    }

    drop(store);
    remote_groups.sort_by(|left, right| {
        right
            .online
            .cmp(&left.online)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.id.cmp(&right.id))
    });
    let mut all = Vec::with_capacity(1 + remote_groups.len());
    all.push(local_group);
    all.extend(remote_groups);
    Ok(all)
}

fn load_remote_device_canvas_document(
    group: &LogicalCanvasDevice,
    target_param: &str,
    device_registry: &SharedDeviceRegistryStore,
    control_plane_root: &Path,
) -> Result<Arc<otter_canvas::OtterCanvasDocument>> {
    if let Some(snapshot) = otter_sync::device_canvas_snapshot(control_plane_root, &group.id)? {
        return snapshot.document(target_param);
    }
    load_projected_device_canvas_document(group, target_param, device_registry)
}

fn load_projected_device_canvas_document(
    group: &LogicalCanvasDevice,
    target_param: &str,
    device_registry: &SharedDeviceRegistryStore,
) -> Result<Arc<otter_canvas::OtterCanvasDocument>> {
    let (projected, latest_ts) = {
        let store = device_registry
            .lock()
            .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?;
        let mut items = Vec::new();
        let mut latest: Option<u64> = None;
        for record in store.projections.records.values() {
            if record.unlinked {
                continue;
            }
            if record.envelope.source.device_id != group.id
                && record.receiver.as_deref() != Some(group.id.as_str())
            {
                continue;
            }
            latest = Some(latest.map_or(record.updated_at_ms, |cur| cur.max(record.updated_at_ms)));
            items.push(otter_canvas::ProjectedStickerInput {
                unit_id: record.envelope.source.unit_id.clone(),
                width: record.snapshot.width,
                height: record.snapshot.height,
                revision: record.revision,
                image_base64: record.snapshot.image_base64.clone(),
            });
        }
        (items, latest)
    };

    let available = group.online || !projected.is_empty();
    Ok(Arc::new(
        otter_canvas::OtterCanvasDocument::from_projected_items(
            &projected,
            latest_ts.map(|ts| ts.to_string()),
            available,
            target_param,
        ),
    ))
}

fn load_targeted_otter_canvas_document(
    target: Option<&str>,
    device_registry: &SharedDeviceRegistryStore,
    walls: &SharedWallStore,
    control_plane_root: &Path,
) -> Result<Arc<otter_canvas::OtterCanvasDocument>> {
    let trimmed = target.map(str::trim).filter(|value| !value.is_empty());
    let Some(target_str) = trimmed else {
        return load_active_otter_canvas_document();
    };
    if target_str == "device:device-000-local" {
        return load_active_otter_canvas_document();
    }

    if let Some(device_id) = target_str.strip_prefix("device:") {
        let devices = collect_logical_canvas_devices(device_registry)?;
        let Some(group) = devices.iter().find(|item| item.matches_id(device_id)) else {
            return Ok(Arc::new(
                otter_canvas::OtterCanvasDocument::from_projected_items(
                    &[],
                    None,
                    false,
                    target_str,
                ),
            ));
        };
        if group.is_local {
            return load_active_otter_canvas_document();
        }
        return load_remote_device_canvas_document(
            group,
            target_str,
            device_registry,
            control_plane_root,
        );
    }

    if let Some(output_id) = target_str.strip_prefix("display:") {
        let local_doc = load_active_otter_canvas_document()?;
        let displays = wall_store::enumerate_local_displays();
        let Some(display) = displays.iter().find(|item| item.output_id == output_id) else {
            return Ok(local_doc);
        };
        let rect = otter_canvas::OtterCanvasBounds {
            x: display.x as f64,
            y: display.y as f64,
            width: display.width as f64,
            height: display.height as f64,
        };
        return Ok(Arc::new(local_doc.scoped_to_rect(rect, Some(target_str))));
    }

    if let Some(group_id) = target_str.strip_prefix("group:") {
        let local_doc = load_active_otter_canvas_document()?;
        return Ok(Arc::new(
            local_doc.scoped_to_group(group_id, Some(target_str)),
        ));
    }

    if let Some(wall_id) = target_str.strip_prefix("wall:") {
        walls.refresh_local_displays_if_due();
        let wall_state = walls
            .snapshot(None)
            .map_err(|err| anyhow::anyhow!(err.message))?;
        let Some(layout) = wall_state
            .layouts
            .iter()
            .find(|item| item.wall_id == wall_id)
        else {
            return Ok(Arc::new(
                otter_canvas::OtterCanvasDocument::from_projected_items(
                    &[],
                    None,
                    false,
                    target_str,
                ),
            ));
        };
        let local_displays = wall_store::enumerate_local_displays();
        let local_doc = load_active_otter_canvas_document()?;
        let logical_devices = collect_logical_canvas_devices(device_registry)?;
        let mut mappings = Vec::new();

        for tile in &layout.tiles {
            let Some(endpoint_status) = wall_state
                .endpoints
                .iter()
                .find(|entry| entry.endpoint.endpoint_id == tile.endpoint_id)
            else {
                continue;
            };
            let ep = &endpoint_status.endpoint;
            let crop = tile.normalized_crop();
            let (doc, base_x, base_y, base_w, base_h) =
                if ep.device_id == wall_store::LOCAL_HOST_DEVICE_ID {
                    if let Some(disp) = local_displays
                        .iter()
                        .find(|item| item.output_id == ep.output_id)
                    {
                        (
                            Arc::clone(&local_doc),
                            disp.x as f64,
                            disp.y as f64,
                            disp.width as f64,
                            disp.height as f64,
                        )
                    } else {
                        (
                            Arc::clone(&local_doc),
                            0.0,
                            0.0,
                            ep.pixel_size.width as f64,
                            ep.pixel_size.height as f64,
                        )
                    }
                } else if let Some(group) = logical_devices
                    .iter()
                    .find(|item| item.matches_id(&ep.device_id))
                {
                    let remote_doc = if group.is_local {
                        Arc::clone(&local_doc)
                    } else {
                        load_remote_device_canvas_document(
                            group,
                            target_str,
                            device_registry,
                            control_plane_root,
                        )?
                    };
                    (
                        remote_doc,
                        0.0,
                        0.0,
                        ep.pixel_size.width as f64,
                        ep.pixel_size.height as f64,
                    )
                } else {
                    continue;
                };

            let raw_source_rect = otter_canvas::OtterCanvasBounds {
                x: base_x + crop.x * base_w,
                y: base_y + crop.y * base_h,
                width: crop.width * base_w,
                height: crop.height * base_h,
            };
            let source_rect = if ep.device_id == wall_store::LOCAL_HOST_DEVICE_ID {
                doc.physical_to_logical_bounds(raw_source_rect)
            } else {
                raw_source_rect
            };
            mappings.push(otter_canvas::OtterCanvasTileMapping {
                source_rect,
                target_rect: otter_canvas::OtterCanvasBounds {
                    x: tile.rect.x,
                    y: tile.rect.y,
                    width: tile.rect.width,
                    height: tile.rect.height,
                },
                document: doc,
            });
        }
        return Ok(Arc::new(
            otter_canvas::OtterCanvasDocument::from_wall_tiles(&mappings, target_str),
        ));
    }

    load_active_otter_canvas_document()
}

// from_projected_items emits one node per linked record, even for repeated unit
// IDs. Count both ends once without copying image data or constructing previews.
fn projected_canvas_counts<'a>(
    devices: &'a [LogicalCanvasDevice],
    synced: &BTreeMap<String, usize>,
    device_registry: &SharedDeviceRegistryStore,
) -> Result<HashMap<&'a str, usize>> {
    let mut counts: HashMap<_, _> = devices
        .iter()
        .filter(|device| !device.is_local && !synced.contains_key(&device.id))
        .map(|device| (device.id.as_str(), 0))
        .collect();
    if counts.is_empty() {
        return Ok(counts);
    }
    let store = device_registry
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry is unavailable"))?;
    for record in store.projections.records.values().filter(|r| !r.unlinked) {
        let source = record.envelope.source.device_id.as_str();
        if let Some(count) = counts.get_mut(source) {
            *count += 1;
        }
        if let Some(receiver) = record.receiver.as_deref().filter(|id| *id != source) {
            if let Some(count) = counts.get_mut(receiver) {
                *count += 1;
            }
        }
    }
    Ok(counts)
}

fn list_otter_canvas_sources(
    device_registry: &SharedDeviceRegistryStore,
    walls: &SharedWallStore,
    control_plane_root: &Path,
) -> Result<(u16, String)> {
    walls.refresh_local_displays_if_due();
    let local_doc = load_active_otter_canvas_document()?;
    let logical_devices = collect_logical_canvas_devices(device_registry)?;
    let synced = if logical_devices.iter().any(|device| !device.is_local) {
        otter_sync::device_canvas_counts(control_plane_root)?
    } else {
        BTreeMap::new()
    };
    let projected = projected_canvas_counts(&logical_devices, &synced, device_registry)?;
    let mut devices_json = Vec::with_capacity(logical_devices.len());

    for group in &logical_devices {
        let node_count = if group.is_local {
            local_doc.snapshot.nodes.len()
        } else if let Some(count) = synced.get(&group.id) {
            *count
        } else {
            projected[group.id.as_str()]
        };
        devices_json.push(json!({
            "id": format!("device:{}", group.id),
            "deviceId": group.id,
            "name": group.name,
            "isLocal": group.is_local,
            "online": group.online,
            "nodeCount": node_count,
        }));
    }

    let mut desktops_json = Vec::new();
    if let Ok(wall_state) = walls.snapshot(None) {
        for (idx, layout) in wall_state.layouts.iter().enumerate() {
            let name = layout
                .name
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("#{}", idx + 1));
            desktops_json.push(json!({
                "id": format!("wall:{}", layout.wall_id),
                "kind": "wall",
                "name": name,
            }));
        }
    }
    for display in wall_store::enumerate_local_displays() {
        desktops_json.push(json!({
            "id": format!("display:{}", display.output_id),
            "kind": "display",
            "name": format!("{} ({}×{})", display.name, display.width, display.height),
        }));
    }
    for group in &local_doc.groups {
        desktops_json.push(json!({
            "id": format!("group:{}", group.id),
            "kind": "group",
            "name": group.name,
        }));
    }

    Ok((
        200,
        serde_json::to_string(&json!({
            "devices": devices_json,
            "desktops": desktops_json,
        }))?,
    ))
}
