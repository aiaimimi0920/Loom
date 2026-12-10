//! Art dependency declarations and exact immutable Capability Plugin locks.
use super::*;
use crate::capability::{CapabilityPluginRegistry, VerifiedCapabilityPackage};
use crate::framework::ArtCapabilityDependency;
use loom_protocol::{is_safe_capability_package_id, is_safe_capability_publisher_id};
use semver::{Version, VersionReq};
use std::collections::{BTreeMap, BTreeSet};

fn invalid(id: &str, reason: impl std::fmt::Display) -> ArtInstallError {
    ArtInstallError::InvalidPackage(format!("capability dependency `{id}`: {reason}"))
}

pub(super) fn declared_capability_dependencies(
    tool: &ToolDefinition,
) -> Result<Vec<ArtCapabilityDependency>, ArtInstallError> {
    // Keep the new field fail-closed even for legacy manual installs, without
    // tightening unrelated legacy dependency declarations.
    let Some(value) = tool
        .metadata
        .as_ref()
        .and_then(|value| value.pointer("/dependencies/capabilities"))
    else {
        return Ok(Vec::new());
    };
    serde_json::from_value(value.clone())
        .map_err(|error| invalid("metadata.dependencies.capabilities", error))
}

pub(super) fn capability_requirements(
    declarations: &[ArtCapabilityDependency],
) -> Result<BTreeMap<&str, VersionReq>, ArtInstallError> {
    if declarations.len() > 32 {
        return Err(invalid("capabilities", "too many declarations"));
    }
    let mut requirements = BTreeMap::new();
    for declaration in declarations {
        let id = declaration.id.as_str();
        if !id.split_once('/').is_some_and(|(publisher, package)| {
            is_safe_capability_publisher_id(publisher) && is_safe_capability_package_id(package)
        }) {
            return Err(invalid(id, "expected a publisher-qualified capability id"));
        }
        let range = VersionReq::parse(&declaration.version).map_err(|error| invalid(id, error))?;
        if requirements.insert(id, range).is_some() {
            return Err(invalid(id, "duplicate declaration"));
        }
    }
    Ok(requirements)
}

fn verify_trusted(
    registry: &CapabilityPluginRegistry,
    id: &str,
    digest: &str,
) -> Result<VerifiedCapabilityPackage, ArtInstallError> {
    let verified = registry
        .verify_installed_version(id, digest)
        .map_err(|error| invalid(id, error))?;
    loom_plugin_security::TrustPolicy::RequireTrusted
        .enforce(verified.trust_status.clone())
        .map_err(|error| invalid(id, error))?;
    Ok(verified)
}

pub(super) fn resolve_capability_dependency_locks(
    root: &Path,
    declarations: &[ArtCapabilityDependency],
) -> Result<Vec<ResolvedDependency>, ArtInstallError> {
    let registry = CapabilityPluginRegistry::new(root);
    capability_requirements(declarations)?
        .into_iter()
        .map(|(id, requirement)| {
            let package = inspect_installed_capability_dependency(&registry, id, &requirement)?
                .ok_or_else(|| invalid(id, "not installed"))?;
            Ok(ResolvedDependency {
                kind: "capability".to_owned(),
                id: id.to_owned(),
                version: package.manifest.version,
                sha256: package.digest,
            })
        })
        .collect()
}

/// Reuse the user's selection or the staged version awaiting first activation.
/// A damaged or incompatible installation is not an invitation to replace it.
pub fn inspect_installed_capability_dependency(
    registry: &CapabilityPluginRegistry,
    id: &str,
    requirement: &VersionReq,
) -> Result<Option<VerifiedCapabilityPackage>, ArtInstallError> {
    let Some(record) = registry.get(id).map_err(|error| invalid(id, error))? else {
        return Ok(None);
    };
    let digest = if let Some(active) = record.active_digest.as_deref() {
        active
    } else {
        let mut selected: Option<(Version, &str)> = None;
        let mut ambiguous = false;
        for item in &record.versions {
            let version = Version::parse(&item.version).map_err(|error| invalid(id, error))?;
            use std::cmp::Ordering::*;
            match selected
                .as_ref()
                .map(|(prior, _)| version.cmp_precedence(prior))
            {
                Some(Less) => (),
                Some(Equal) => ambiguous = true,
                _ => {
                    ambiguous = false;
                    selected = Some((version, &item.digest));
                }
            }
        }
        if ambiguous {
            return Err(invalid(id, "ambiguous installed version"));
        }
        selected
            .ok_or_else(|| invalid(id, "no installed version"))?
            .1
    };
    let package = verify_trusted(registry, id, digest)?;
    let version = Version::parse(&package.manifest.version).map_err(|error| invalid(id, error))?;
    if !requirement.matches(&version) {
        return Err(invalid(
            id,
            format!("installed version {version} does not match {requirement}"),
        ));
    }
    Ok(Some(package))
}

pub(super) fn verify_capability_dependency_locks(
    root: &Path,
    declarations: &[ArtCapabilityDependency],
    resolved: &[ResolvedDependency],
) -> Result<(), ArtInstallError> {
    let requirements = capability_requirements(declarations)?;
    let registry = CapabilityPluginRegistry::new(root);
    let mut seen = BTreeSet::new();
    for locked in resolved.iter().filter(|item| item.kind == "capability") {
        let id = locked.id.as_str();
        let requirement = requirements
            .get(id)
            .ok_or_else(|| invalid(id, "lock is not declared"))?;
        if !seen.insert(id) {
            return Err(invalid(id, "duplicate lock"));
        }
        let version = Version::parse(&locked.version).map_err(|error| invalid(id, error))?;
        if !requirement.matches(&version) {
            return Err(invalid(
                id,
                "locked version no longer satisfies the Art manifest",
            ));
        }
        let package = verify_trusted(&registry, id, &locked.sha256)?;
        if package.manifest.version != locked.version {
            return Err(invalid(id, "installed version differs from the lock"));
        }
    }
    if seen.len() != requirements.len() {
        return Err(invalid("capabilities", "missing lock"));
    }
    Ok(())
}
