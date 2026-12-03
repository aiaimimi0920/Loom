// Logical Otter companion deduplication so re-paired or restarted sessions do not accumulate stale duplicates.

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

struct DeduplicatedGroup {
    primary_id: String,
    kind: ManagedDeviceKind,
    is_local_otter: bool,
    concrete_host: Option<String>,
    known_names: BTreeSet<String>,
    member_ids: Vec<String>,
}

impl DeviceRegistryStore {
    fn projection_referenced_device_ids(&self) -> BTreeSet<String> {
        self.projection_settings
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
            .collect()
    }

    /// Collapses offline, unreferenced duplicate approved Otter records for the same logical host,
    /// upgrading generic `Otter Native` local fallback names to the concrete host name.
    fn prune_duplicate_devices(&mut self, now: u64) -> Vec<String> {
        let local_host_name = self
            .devices
            .get("device-000-local")
            .map(|device| device.name.trim().to_owned())
            .filter(|name| !name.is_empty());
        let local_norm_name = local_host_name
            .as_deref()
            .map(normalize_managed_device_name);
        let referenced_ids = self.projection_referenced_device_ids();

        let mut candidates: Vec<ManagedDevice> = self
            .devices
            .values()
            .filter(|device| !device.is_local && device.approval == "approved")
            .cloned()
            .collect();

        candidates.sort_by(|left, right| {
            let left_online = managed_device_online_state(self, left, now).0;
            let right_online = managed_device_online_state(self, right, now).0;
            let left_ref = referenced_ids.contains(&left.id);
            let right_ref = referenced_ids.contains(&right.id);
            let left_named = !is_generic_otter_fallback_name(&left.name);
            let right_named = !is_generic_otter_fallback_name(&right.name);
            (
                right_online,
                right_ref,
                right.enabled,
                right_named,
                right.last_seen_at.unwrap_or(0),
                right.created_at,
            )
                .cmp(&(
                    left_online,
                    left_ref,
                    left.enabled,
                    left_named,
                    left.last_seen_at.unwrap_or(0),
                    left.created_at,
                ))
                .then_with(|| left.id.cmp(&right.id))
        });

        let mut groups: Vec<DeduplicatedGroup> = Vec::new();
        for device in &candidates {
            let norm_name = normalize_managed_device_name(&device.name);
            let concrete_host = extract_concrete_device_host(&device.address);
            let is_local_otter = device.address.trim().eq_ignore_ascii_case("otter://local")
                || (matches!(device.kind, ManagedDeviceKind::Computer)
                    && local_norm_name.as_deref() == Some(norm_name.as_str())
                    && matches!(concrete_host.as_deref(), None | Some("loopback")));

            if let Some(group) = groups.iter_mut().find(|group| {
                (group.is_local_otter && is_local_otter)
                    || (group.kind == device.kind
                        && group.known_names.contains(&norm_name)
                        && !concrete_hosts_conflict(
                            group.concrete_host.as_deref(),
                            concrete_host.as_deref(),
                        ))
            }) {
                group.known_names.insert(norm_name);
                if is_local_otter {
                    group.is_local_otter = true;
                    if let Some(local_norm) = &local_norm_name {
                        group.known_names.insert(local_norm.clone());
                    }
                }
                if group.concrete_host.is_none() && concrete_host.is_some() {
                    group.concrete_host = concrete_host;
                }
                group.member_ids.push(device.id.clone());
            } else {
                let mut known_names = BTreeSet::new();
                known_names.insert(norm_name);
                if is_local_otter {
                    if let Some(local_norm) = &local_norm_name {
                        known_names.insert(local_norm.clone());
                    }
                }
                groups.push(DeduplicatedGroup {
                    primary_id: device.id.clone(),
                    kind: device.kind,
                    is_local_otter,
                    concrete_host,
                    known_names,
                    member_ids: vec![device.id.clone()],
                });
            }
        }

        let mut pruned_ids = Vec::new();
        for group in groups {
            if group.is_local_otter {
                if let (Some(host_label), Some(primary)) = (
                    local_host_name.as_deref(),
                    self.devices.get_mut(&group.primary_id),
                ) {
                    if is_generic_otter_fallback_name(&primary.name) {
                        primary.name = host_label.to_owned();
                    }
                }
            }
            for dup_id in group.member_ids.into_iter().skip(1) {
                let is_online = self
                    .devices
                    .get(&dup_id)
                    .is_some_and(|dup| managed_device_online_state(self, dup, now).0);
                if is_online || referenced_ids.contains(&dup_id) {
                    continue;
                }
                if self.devices.remove(&dup_id).is_some() {
                    pruned_ids.push(dup_id);
                }
            }
        }
        for dup_id in &pruned_ids {
            self.revoke_device_sessions(dup_id);
        }
        pruned_ids
    }
}
