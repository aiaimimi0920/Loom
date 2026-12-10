use super::*;

pub fn verify_art_package_integrity(
    control_plane_root: &Path,
    tool: &ToolDefinition,
    framework_registry: &FrameworkRegistry,
) -> Result<(), ArtInstallError> {
    verify_art_package_integrity_inner(control_plane_root, tool, framework_registry, false, None)
        .map(|_| ())
}

/// Automatic store dependency reuse must re-check the currently pinned publisher key.
pub fn verify_trusted_art_dependency(
    control_plane_root: &Path,
    tool: &ToolDefinition,
    framework_registry: &FrameworkRegistry,
) -> Result<(), ArtInstallError> {
    verify_art_package_integrity_inner(control_plane_root, tool, framework_registry, true, None)
        .map(|_| ())
}

pub(super) fn verify_art_package_integrity_inner(
    control_plane_root: &Path,
    tool: &ToolDefinition,
    framework_registry: &FrameworkRegistry,
    require_trusted: bool,
    parent: Option<&str>,
) -> Result<ArtVersionPointer, ArtInstallError> {
    let identity = tool.qualified_id();
    let mut verification = LockVerification::new(identity.clone(), require_trusted);
    if let Some(parent) = parent {
        if !verification.visiting.insert(parent.to_owned()) {
            return Err(ArtInstallError::InvalidPackage(format!(
                "Art dependency cycle detected at `{identity}`"
            )));
        }
    }
    {
        let art_root = art_root_for_tool(control_plane_root, tool)?;
        let activation = read_art_activation(&art_root.join("active.json")).ok_or_else(|| {
            ArtInstallError::InvalidPackage(format!("Art `{}` has no activation state", tool.id))
        })?;
        if !art_activation_is_safe(&activation) {
            return Err(ArtInstallError::InvalidPackage(
                "Art activation state contains an unsafe version path".to_owned(),
            ));
        }
        let active_dir = art_root.join(&activation.active.path);
        let package_tool: ToolDefinition =
            serde_json::from_slice(&std::fs::read(active_dir.join(MANIFEST_NAME))?)?;
        if package_tool.qualified_id() != identity {
            return Err(ArtInstallError::InvalidPackage(
                "active Art manifest identity does not match the registry".to_owned(),
            ));
        }
        let security = read_art_package_security(&package_tool);
        let expected_version = security.version.as_deref().unwrap_or("0.0.0");
        if activation.active.version != expected_version {
            return Err(ArtInstallError::InvalidPackage(
                "active Art version does not match its manifest".to_owned(),
            ));
        }
        let trust_store = TrustStore::load(&control_plane_root.join("plugin-trust.json"))
            .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
        let trust_status = verify_package_signature(
            &active_dir,
            security.publisher.as_ref(),
            security.signature.as_ref(),
            &trust_store,
        )
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
        if require_trusted {
            loom_plugin_security::TrustPolicy::RequireTrusted
                .enforce(trust_status)
                .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
        } else if !activation.local_authoring && !activation.bundled_catalog {
            trust_store
                .effective_policy()
                .enforce(trust_status)
                .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
        }
        let digest = canonical_package_digest(
            &active_dir,
            security
                .signature
                .as_ref()
                .map(|signature| signature.file.as_str()),
        )
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
        if digest != activation.active.digest || !activation.active.path.ends_with(&digest[..12]) {
            return Err(ArtInstallError::InvalidPackage(
                "active Art digest does not match its immutable version pointer".to_owned(),
            ));
        }
        verify_art_lockfile(
            control_plane_root,
            Path::new(&activation.active.lockfile),
            &art_root,
            &active_dir,
            &package_tool,
            framework_registry,
            &mut verification,
        )?;
        Ok(activation.active)
    }
}

pub(super) struct LockVerification {
    visiting: std::collections::BTreeSet<String>,
    remaining: Option<usize>,
}

impl LockVerification {
    pub(super) fn new(identity: String, trusted: bool) -> Self {
        Self {
            visiting: std::collections::BTreeSet::from([identity]),
            remaining: trusted.then_some(64),
        }
    }

    fn charge(&mut self, count: usize) -> Result<(), ArtInstallError> {
        if let Some(remaining) = &mut self.remaining {
            *remaining = remaining
                .checked_sub(count)
                .filter(|_| self.visiting.len() <= 8)
                .ok_or_else(|| {
                    ArtInstallError::InvalidPackage(
                        "trusted Art lock verification budget exceeded".into(),
                    )
                })?;
        }
        Ok(())
    }
}

pub(super) fn verify_art_lockfile(
    control_plane_root: &Path,
    lockfile_path: &Path,
    art_root: &Path,
    art_dir: &Path,
    tool: &ToolDefinition,
    framework_registry: &FrameworkRegistry,
    verification: &mut LockVerification,
) -> Result<(), ArtInstallError> {
    let canonical_root = std::fs::canonicalize(art_root)?;
    let canonical_lockfile = std::fs::canonicalize(lockfile_path)?;
    if !canonical_lockfile.starts_with(&canonical_root) {
        return Err(ArtInstallError::InvalidPackage(
            "Art lockfile escapes the Art package root".to_owned(),
        ));
    }
    let lockfile: PluginLockfile = serde_json::from_slice(&std::fs::read(&canonical_lockfile)?)?;
    let require_trusted = verification.remaining.is_some();
    verification.charge(lockfile.resolved.len())?;
    let security = read_art_package_security(tool);
    let expected_version = security.version.as_deref().unwrap_or("0.0.0");
    let expected_identity = tool.qualified_id();
    if lockfile.schema_version != loom_protocol::PLUGIN_LOCKFILE_SCHEMA_VERSION
        || lockfile.package_id != expected_identity
        || lockfile.package_version != expected_version
    {
        return Err(ArtInstallError::InvalidPackage(
            "Art lockfile identity, version, or schema version is invalid".to_owned(),
        ));
    }
    let declared = read_dependencies(tool);
    let mut frameworks = lockfile
        .resolved
        .iter()
        .filter(|dependency| dependency.kind == "framework");
    let framework = frameworks
        .next()
        .filter(|_| frameworks.next().is_none())
        .ok_or_else(|| {
            ArtInstallError::InvalidPackage("Art must lock exactly one framework".to_owned())
        })?;
    verify_locked_framework(tool, framework, framework_registry, require_trusted)?;
    validate_art_dependency_lock_set(&declared.arts, &lockfile.resolved)?;
    validate_mcp_dependency_lock_set(&declared.mcp_servers, &lockfile.resolved)?;
    verify_capability_dependency_locks(
        control_plane_root,
        &declared_capability_dependencies(tool)?,
        &lockfile.resolved,
    )?;
    for dependency in &lockfile.resolved {
        match dependency.kind.as_str() {
            "framework" => {}
            "binary" => {
                let relative = Path::new(&dependency.id);
                if relative.is_absolute()
                    || relative.components().any(|component| {
                        matches!(
                            component,
                            Component::ParentDir | Component::RootDir | Component::Prefix(_)
                        )
                    })
                {
                    return Err(ArtInstallError::InvalidPackage(format!(
                        "locked binary path `{}` is invalid",
                        dependency.id
                    )));
                }
                let actual = sha256_hex(&std::fs::read(art_dir.join(relative))?);
                if actual != dependency.sha256 {
                    return Err(ArtInstallError::InvalidPackage(format!(
                        "locked binary `{}` digest mismatch",
                        dependency.id
                    )));
                }
            }
            "art" => {
                let locked_digest_is_valid = dependency.sha256.len() == 64
                    && dependency
                        .sha256
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit());
                if !locked_digest_is_valid {
                    return Err(ArtInstallError::InvalidPackage(format!(
                        "locked Art dependency `{}` has an invalid digest",
                        dependency.id
                    )));
                }
                let (child_root, child_dir, child_tool) = locate_exact_installed_art_package(
                    control_plane_root,
                    &dependency.id,
                    &dependency.version,
                    &dependency.sha256,
                    require_trusted,
                )?;
                if !verification.visiting.insert(dependency.id.clone()) {
                    return Err(ArtInstallError::InvalidPackage(format!(
                        "Art dependency cycle detected at `{}`",
                        dependency.id
                    )));
                }
                let child_lockfile = child_root
                    .join("locks")
                    .join(format!("{}.json", dependency.sha256));
                let verified = verify_art_lockfile(
                    control_plane_root,
                    &child_lockfile,
                    &child_root,
                    &child_dir,
                    &child_tool,
                    framework_registry,
                    verification,
                );
                verification.visiting.remove(&dependency.id);
                verified?;
            }
            "mcp" => {
                let exact = ArtMcpServerDependency {
                    id: dependency.id.clone(),
                    version: format!("={}", dependency.version),
                };
                let active = resolve_mcp_dependency_locks(
                    control_plane_root,
                    std::slice::from_ref(&exact),
                    require_trusted,
                )?;
                if active.len() != 1 || !active[0].sha256.eq_ignore_ascii_case(&dependency.sha256) {
                    return Err(ArtInstallError::InvalidPackage(format!(
                        "locked MCP dependency `{}` is unavailable or has changed",
                        dependency.id
                    )));
                }
            }
            "capability" => {} // Checked as a set against the signed manifest above.
            kind => {
                return Err(ArtInstallError::InvalidPackage(format!(
                    "Art lockfile contains unsupported dependency kind `{kind}`"
                )))
            }
        }
    }
    Ok(())
}

fn verify_locked_framework(
    tool: &ToolDefinition,
    dependency: &ResolvedDependency,
    registry: &FrameworkRegistry,
    require_trusted: bool,
) -> Result<(), ArtInstallError> {
    let reference = crate::framework::framework_id_for_execution(&tool.execution);
    let status = if require_trusted {
        registry.inspect_trusted_art_framework(
            &tool.qualified_id(),
            reference,
            &semver::VersionReq::STAR,
        )
    } else {
        registry.dependency_status(reference)
    }
    .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?
    .filter(|status| status.qualified_id == dependency.id)
    .ok_or_else(|| ArtInstallError::FrameworkNotReady {
        art_id: tool.id.clone(),
        framework: dependency.id.clone(),
        reason: "locked".to_owned(),
    })?;
    if status.version.as_deref() != Some(dependency.version.as_str()) {
        return Err(ArtInstallError::InvalidPackage(format!(
            "locked framework `{}` version is no longer active",
            dependency.id
        )));
    }
    let runtime_dir = status.runtime_dir.ok_or_else(|| {
        ArtInstallError::InvalidPackage(format!(
            "locked framework `{}` has no runtime directory",
            dependency.id
        ))
    })?;
    let actual = canonical_package_digest(&runtime_dir, None)
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
    if actual != dependency.sha256 {
        return Err(ArtInstallError::InvalidPackage(format!(
            "locked framework `{}` digest mismatch",
            dependency.id
        )));
    }
    Ok(())
}

pub(super) fn locate_exact_installed_art_package(
    control_plane_root: &Path,
    art_id: &str,
    version: &str,
    digest: &str,
    require_trusted: bool,
) -> Result<(PathBuf, PathBuf, ToolDefinition), ArtInstallError> {
    let art_root = art_root_for_reference(control_plane_root, art_id).ok_or_else(|| {
        ArtInstallError::InvalidPackage(format!(
            "locked Art dependency `{art_id}` has an invalid identity"
        ))
    })?;
    let activation = read_art_activation(&art_root.join("active.json")).ok_or_else(|| {
        ArtInstallError::InvalidPackage(format!(
            "locked Art dependency `{art_id}` is not installed"
        ))
    })?;
    if !art_activation_is_safe(&activation) {
        return Err(ArtInstallError::InvalidPackage(format!(
            "locked Art dependency `{art_id}` has unsafe activation state"
        )));
    }
    let mut matches = Vec::new();
    for entry in std::fs::read_dir(art_root.join("versions"))? {
        let path = entry?.path();
        if !path.is_dir() || !path.join(MANIFEST_NAME).is_file() {
            continue;
        }
        let tool: ToolDefinition =
            serde_json::from_slice(&std::fs::read(path.join(MANIFEST_NAME))?)?;
        let security = read_art_package_security(&tool);
        if tool.qualified_id() != art_id
            || security.version.as_deref().unwrap_or("0.0.0") != version
        {
            continue;
        }
        let actual = canonical_package_digest(
            &path,
            security
                .signature
                .as_ref()
                .map(|signature| signature.file.as_str()),
        )
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
        if actual.eq_ignore_ascii_case(digest)
            && path.ends_with(format!("{version}-{}", &actual[..12]))
        {
            let trust_store = TrustStore::load(&control_plane_root.join("plugin-trust.json"))
                .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
            let trust_status = verify_package_signature(
                &path,
                security.publisher.as_ref(),
                security.signature.as_ref(),
                &trust_store,
            )
            .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
            if require_trusted {
                loom_plugin_security::TrustPolicy::RequireTrusted
                    .enforce(trust_status)
                    .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
            } else if !activation.local_authoring && !activation.bundled_catalog {
                trust_store
                    .effective_policy()
                    .enforce(trust_status)
                    .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
            }
            matches.push((path, tool));
        }
    }
    if matches.len() != 1 {
        return Err(ArtInstallError::InvalidPackage(format!(
            "locked Art dependency `{art_id}` version `{version}` and digest `{digest}` is {}",
            if matches.is_empty() {
                "unavailable"
            } else {
                "ambiguous"
            }
        )));
    }
    let (art_dir, tool) = matches.remove(0);
    Ok((art_root, art_dir, tool))
}
