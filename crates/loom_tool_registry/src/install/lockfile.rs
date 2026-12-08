use super::*;

pub(super) fn resolve_art_dependency_locks(
    control_plane_root: &Path,
    art_references: &[String],
    framework_registry: &FrameworkRegistry,
    tool_registry: &ToolRegistry,
    trusted_parent: Option<&str>,
) -> Result<Vec<ResolvedDependency>, ArtInstallError> {
    let require_trusted = trusted_parent.is_some();
    let mut resolved = Vec::with_capacity(art_references.len());
    let mut identities = std::collections::BTreeSet::new();
    for reference in art_references {
        if !is_safe_art_reference(reference) {
            return Err(ArtInstallError::InvalidPackage(format!(
                "Art dependency reference `{reference}` is invalid"
            )));
        }
        let child = tool_registry
            .get_tool(reference)
            .map_err(|error| ArtInstallError::Registry(error.to_string()))?
            .ok_or_else(|| {
                ArtInstallError::InvalidPackage(format!(
                    "Art dependency `{reference}` is not installed"
                ))
            })?;
        let identity = child.qualified_id();
        if require_trusted && (!child.enabled || identity != *reference) {
            return Err(ArtInstallError::InvalidPackage(format!(
                "Art dependency `{reference}` is disabled or has changed identity"
            )));
        }
        if !identities.insert(identity.clone()) {
            return Err(ArtInstallError::InvalidPackage(format!(
                "Art dependency `{reference}` resolves to duplicate `{identity}`"
            )));
        }
        let pointer = verify_art_package_integrity_inner(
            control_plane_root,
            &child,
            framework_registry,
            require_trusted,
            trusted_parent,
        )
        .map_err(|error| {
            ArtInstallError::InvalidPackage(format!(
                "Art dependency `{identity}` integrity verification failed: {error}"
            ))
        })?;
        resolved.push(ResolvedDependency {
            kind: "art".to_owned(),
            id: identity,
            version: pointer.version,
            sha256: pointer.digest,
        });
    }
    Ok(resolved)
}

pub(super) fn ready_art_framework(
    registry: &FrameworkRegistry,
    art_id: &str,
    qualified_art_id: &str,
    reference: &str,
    version: Option<&str>,
    require_trusted: bool,
) -> Result<crate::framework::FrameworkStatus, ArtInstallError> {
    let unavailable = |reason: String| ArtInstallError::FrameworkNotReady {
        art_id: art_id.to_owned(),
        framework: reference.to_owned(),
        reason,
    };
    let range = version
        .map(semver::VersionReq::parse)
        .transpose()
        .map_err(|error| {
            ArtInstallError::InvalidPackage(format!(
                "invalid frameworkVersion requirement: {error}"
            ))
        })?;
    let status = if require_trusted {
        registry.inspect_trusted_art_framework(
            qualified_art_id,
            reference,
            range.as_ref().unwrap_or(&semver::VersionReq::STAR),
        )
    } else {
        registry.dependency_status(reference)
    }
    .map_err(|error| unavailable(error.to_string()))?
    .filter(|status| status.installed)
    .ok_or_else(|| unavailable("installed".to_owned()))?;
    if !status.ready {
        return Err(unavailable("ready".to_owned()));
    }
    if !require_trusted {
        if let Some(range) = range {
            let installed = status.version.as_deref().unwrap_or_default();
            let version = semver::Version::parse(installed)
                .map_err(|error| unavailable(format!("installed version is invalid: {error}")))?;
            if !range.matches(&version) {
                return Err(unavailable(format!(
                    "compatible: requires {range}, installed {installed}"
                )));
            }
        }
    }
    Ok(status)
}

pub(super) fn write_art_lockfile(
    path: &Path,
    art_id: &str,
    art_version: &str,
    framework: crate::framework::FrameworkStatus,
    binaries: &[ArtBinary],
    art_dir: &Path,
    art_dependencies: &[ResolvedDependency],
) -> Result<(), ArtInstallError> {
    let framework_dir =
        framework
            .runtime_dir
            .ok_or_else(|| ArtInstallError::FrameworkNotReady {
                art_id: art_id.to_owned(),
                framework: framework.qualified_id.clone(),
                reason: "missing runtime directory".to_owned(),
            })?;
    let framework_digest = canonical_package_digest(&framework_dir, None)
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
    let mut resolved = vec![ResolvedDependency {
        kind: "framework".to_owned(),
        id: framework.qualified_id,
        version: framework.version.unwrap_or_else(|| "0.0.0".to_owned()),
        sha256: framework_digest,
    }];
    for binary in binaries {
        let bytes = std::fs::read(art_dir.join(binary.name.replace('\\', "/")))?;
        resolved.push(ResolvedDependency {
            kind: "binary".to_owned(),
            id: binary.name.clone(),
            version: "pinned".to_owned(),
            sha256: sha256_hex(&bytes),
        });
    }
    resolved.extend_from_slice(art_dependencies);
    let lockfile = PluginLockfile {
        schema_version: loom_protocol::PLUGIN_LOCKFILE_SCHEMA_VERSION,
        package_id: art_id.to_owned(),
        package_version: art_version.to_owned(),
        resolved,
    };
    let mut bytes = serde_json::to_vec_pretty(&lockfile)?;
    bytes.push(b'\n');
    std::fs::write(path, bytes)?;
    Ok(())
}
