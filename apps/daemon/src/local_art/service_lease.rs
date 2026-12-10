//! Service tasks retain only verified grant scope and session revocation handles; never store Device tokens or auto-extend grants.
use super::*;

pub(super) struct Lease {
    root: PathBuf,
    tools: ToolRegistry,
    grant: Grant,
    approval: policy::Approval,
    guard: DeviceGuard,
}
impl Lease {
    pub(super) fn new(
        s: &Services<'_>,
        grant: Grant,
        approval: policy::Approval,
        guard: DeviceGuard,
    ) -> Self {
        Self {
            root: s.root.to_path_buf(),
            tools: s.tools.clone(),
            grant,
            approval,
            guard,
        }
    }
    pub(super) fn expires(&self) -> u64 {
        self.grant
            .expires_at_ms
            .min(self.guard.expires)
            .min(self.approval.valid_until_ms)
    }
    pub(super) fn grant_expires(&self) -> u64 {
        self.grant.expires_at_ms
    }
    pub(super) fn session(&self) -> &Arc<AtomicBool> {
        &self.guard.revoked
    }
    pub(super) fn valid(&self) -> bool {
        self.valid_for(false)
    }
    pub(super) fn valid_for(&self, art_action: bool) -> bool {
        let now = unix_time_millis();
        let binding = &self.grant.binding;
        now >= self.grant.issued_at_ms
            && now < self.expires()
            && !self.guard.revoked.load(Ordering::Acquire)
            && policy::approved(&self.root, &self.grant, now, &self.guard)
                .is_ok_and(|value| value == self.approval)
            && self
                .tools
                .get_tool(&binding.art_id)
                .ok()
                .flatten()
                .is_some_and(|tool| {
                    tool.enabled
                        && tool.qualified_id() == binding.art_id
                        // Online Art actions stop when the active package is replaced, even if the old version remains installed.
                        && (!art_action
                            || tool.metadata.as_ref().and_then(|metadata| metadata.get("artPackage"))
                                .is_some_and(|package| {
                                    package.get("version").and_then(Value::as_str) == Some(&binding.art_version)
                                        && package.get("digest").and_then(Value::as_str) == Some(&binding.package_digest)
                                }))
                })
    }
    pub(super) fn same_session(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.guard.revoked, &other.guard.revoked)
    }
}
