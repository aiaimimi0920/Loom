//! Trusted framework prerequisites for automatic Art installation.
use super::*;
use semver::{Version, VersionReq};

pub(super) struct FrameworkDependencySelection<'a> {
    pub reference: &'a str,
    pub identity: &'a str,
    pub range: &'a VersionReq,
}

impl FrameworkRegistry {
    /// Resolve short IDs using the same uniqueness rules as execution.
    pub(crate) fn dependency_status(
        &self,
        reference: &str,
    ) -> Result<Option<FrameworkStatus>, FrameworkError> {
        Ok(self
            .resolve_state_key(reference)?
            .map(|key| self.status_of(&key)))
    }

    /// Official Arts using the legacy short built-in names must not silently
    /// bind a same-named framework published by someone else.
    pub fn inspect_trusted_art_framework(
        &self,
        art_identity: &str,
        reference: &str,
        range: &VersionReq,
    ) -> Result<Option<FrameworkStatus>, FrameworkError> {
        let status = self.inspect_trusted_dependency(reference, range)?;
        if status.as_ref().is_some_and(|status| {
            art_identity.starts_with("neuro.official/")
                && FRAMEWORK_IDS.contains(&reference)
                && status.qualified_id.strip_prefix("neuro.official/") != Some(reference)
        }) {
            return Err(invalid(
                reference,
                "official Art requires the official framework",
            ));
        }
        Ok(status)
    }

    /// An existing incompatible, untrusted or disabled installation is not missing.
    pub(super) fn inspect_trusted_dependency(
        &self,
        reference: &str,
        range: &VersionReq,
    ) -> Result<Option<FrameworkStatus>, FrameworkError> {
        let Some(key) = self.resolve_state_key(reference)? else {
            return Ok(None);
        };
        let status = self.status_of(&key);
        if !status.ready
            || status.qualified_id != key
            || status.trust_status != PackageTrustStatus::Trusted
        {
            return Err(invalid(
                reference,
                "installed framework is disabled, damaged, or untrusted",
            ));
        }
        verify_version(
            reference,
            status.version.as_deref().unwrap_or_default(),
            range,
        )?;
        Ok(Some(status))
    }

    /// Rechecks the signed manifest under the same transaction as normal installs.
    /// `reference` can be a legacy short ID, but the selected bytes must be qualified.
    pub fn install_trusted_dependency(
        &self,
        bytes: &[u8],
        reference: &str,
        identity: &str,
        range: &VersionReq,
    ) -> Result<FrameworkStatus, FrameworkError> {
        if !identity.contains('/')
            || !is_valid_framework_reference(identity)
            || (reference != identity && reference != framework_local_id(identity))
        {
            return Err(invalid(reference, "invalid framework selection"));
        }
        if bytes.is_empty() || bytes.len() as u64 > FRAMEWORK_PACKAGE_MAX_BYTES {
            return Err(invalid(
                reference,
                "framework package exceeds its byte budget",
            ));
        }
        self.install_framework_package_zip(
            bytes,
            Some(identity),
            Some(FrameworkDependencySelection {
                reference,
                identity,
                range,
            }),
        )
    }
}

pub(super) fn verify_version(
    id: &str,
    version: &str,
    range: &VersionReq,
) -> Result<(), FrameworkError> {
    let version = Version::parse(version).map_err(|error| invalid(id, error))?;
    if !range.matches(&version) {
        return Err(invalid(
            id,
            format!("version {version} does not match {range}"),
        ));
    }
    Ok(())
}

pub(super) fn invalid(id: &str, reason: impl std::fmt::Display) -> FrameworkError {
    FrameworkError::InvalidPackage {
        id: id.to_owned(),
        reason: reason.to_string(),
    }
}
