// Only the explicitly registered local companion can have legacy aliases.

fn is_generic_otter_fallback_name(name: &str) -> bool {
    let name = name.trim();
    name.eq_ignore_ascii_case("otter native") || name.eq_ignore_ascii_case("otter")
}

fn is_explicit_local_otter(device: &ManagedDevice) -> bool {
    !device.is_local && device.address.trim().eq_ignore_ascii_case("otter://local")
}

fn projection_referenced_device_ids(doc: &projection_settings::Document) -> BTreeSet<&str> {
    doc.groups
        .iter()
        .flat_map(|group| &group.members)
        .filter(|member| member.peer_id.is_none())
        .map(|member| member.device_id.as_str())
        .chain(doc.rules.iter().flat_map(|rule| {
            std::iter::once(rule.device_id.as_str()).chain(
                rule.whitelist
                    .devices
                    .iter()
                    .chain(&rule.blacklist)
                    .filter(|member| member.peer_id.is_none())
                    .map(|member| member.device_id.as_str()),
            )
        }))
        .collect()
}

impl DeviceRegistryStore {
    /// Stage cleanup of offline, enabled local aliases; revoke returned IDs only after persistence succeeds.
    fn prune_duplicate_local_otter(&mut self, now: u64, keep: Option<&str>) -> Vec<String> {
        let local_host_name = self
            .devices
            .get("device-000-local")
            .map(|device| device.name.trim().to_owned())
            .filter(|name| !name.is_empty());
        let Ok(settings) = self.projection_settings.view() else {
            return Vec::new();
        };
        let referenced_ids = projection_referenced_device_ids(settings);

        let mut candidates: Vec<_> = self
            .devices
            .values()
            .filter(|device| {
                is_explicit_local_otter(device) && device.approval == "approved" && device.enabled
            })
            .map(|device| {
                let online = managed_device_online_state(self, device, now).0;
                let pinned = referenced_ids.contains(device.id.as_str());
                let named = !is_generic_otter_fallback_name(&device.name);
                (
                    (
                        online,
                        pinned,
                        named,
                        device.last_seen_at.unwrap_or(0),
                        device.created_at,
                    ),
                    device.id.clone(),
                )
            })
            .collect();

        candidates.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
        let Some((_, primary_id)) = candidates.first() else {
            return Vec::new();
        };
        if let Some(host_label) = local_host_name {
            let primary = self.devices.get_mut(primary_id).expect("candidate exists");
            if is_generic_otter_fallback_name(&primary.name) {
                primary.name = host_label;
            }
        }
        candidates
            .into_iter()
            .skip(1)
            .filter_map(|((online, pinned, ..), id)| {
                if online || pinned || keep == Some(id.as_str()) {
                    return None;
                }
                self.devices.remove(&id);
                Some(id)
            })
            .collect()
    }
}
