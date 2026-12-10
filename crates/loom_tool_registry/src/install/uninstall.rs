use super::*;

pub(super) const LEGACY_ART_UNINSTALL_PREFIX: &str = ".loom-delete-legacy-art-";

fn is_legacy_local_workflow_art(tool: &ToolDefinition, art_id: &str) -> bool {
    let Some(metadata) = &tool.metadata else {
        return false;
    };
    tool.id == art_id
        && matches!(tool.execution, crate::ToolExecution::Workflow { .. })
        && metadata.pointer("/packageSecurity/publisher").is_none()
        && metadata.pointer("/art/qualifiedId").is_none()
        && metadata
            .pointer("/artPackage/qualifiedId")
            .and_then(serde_json::Value::as_str)
            == Some(art_id)
        && metadata
            .pointer("/authoring/origin")
            .and_then(serde_json::Value::as_str)
            == Some("local")
}

fn plain_uninstall_directory(path: &Path) -> Result<bool, ArtInstallError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata_has_link_semantics(&metadata) => Ok(true),
        Ok(_) => Err(ArtInstallError::InvalidPackage(
            "Art uninstall path is not a plain directory".to_owned(),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn check_legacy_art_layout(root: &Path) -> Result<(), ArtInstallError> {
    let invalid_layout = || {
        ArtInstallError::InvalidPackage(
            "legacy Art directory does not have an exclusive local package layout".to_owned(),
        )
    };
    // A flat id is also a possible publisher namespace. Refuse to remove any mixed tree.
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        match entry.file_name().to_str() {
            Some("active.json" | "active.json.tmp" | ART_LIFECYCLE_FILE | "lifecycle.json.tmp")
                if kind.is_file() && !metadata_has_link_semantics(&entry.metadata()?) => {}
            Some("versions" | "state" | "cache" | "outputs" | "locks")
                if plain_uninstall_directory(&entry.path())?
                    && !entry.path().join("versions").try_exists()? => {}
            _ => return Err(invalid_layout()),
        }
    }
    let activation = read_art_activation(&root.join("active.json")).ok_or_else(invalid_layout)?;
    if !activation.local_authoring
        || activation.bundled_catalog
        || !art_activation_is_safe(&activation)
    {
        return Err(invalid_layout());
    }
    Ok(())
}

pub(super) fn recover_legacy_art_uninstall_tombstone(
    tombstone: &Path,
    registry: &ToolRegistry,
) -> Result<bool, ArtInstallError> {
    let Some(id) = uninstall_tombstone_original_name(tombstone, LEGACY_ART_UNINSTALL_PREFIX) else {
        return Ok(false);
    };
    if !plain_uninstall_directory(tombstone)? {
        return Ok(true);
    }
    let installed = registry
        .get_tool(&id)
        .or_else(|error| match error {
            crate::ToolRegistryError::AmbiguousToolId { .. } => Ok(None),
            error => Err(error),
        })
        .map_err(|error| ArtInstallError::Registry(error.to_string()))?
        .is_some_and(|tool| is_legacy_local_workflow_art(&tool, &id));
    if installed {
        let live = tombstone.with_file_name(id);
        if !plain_uninstall_directory(&live)? {
            std::fs::rename(tombstone, live)?;
        }
    } else {
        remove_tree(tombstone)?;
    }
    Ok(true)
}

fn resolve_art_root_for_uninstall(
    control_plane_root: &Path,
    art_id: &str,
    tool: Option<&ToolDefinition>,
) -> Result<PathBuf, ArtInstallError> {
    if let Some(tool) = tool {
        let reference = tool.qualified_id();
        if tool.publisher_identity().is_some() {
            return art_root_for_reference(control_plane_root, &reference)
                .ok_or(ArtInstallError::InvalidArtId(reference));
        }
        return Err(ArtInstallError::InvalidPackage(
            "Art package publisher is required".to_owned(),
        ));
    }

    if art_id.contains('/') {
        return art_root_for_reference(control_plane_root, art_id)
            .ok_or_else(|| ArtInstallError::InvalidArtId(art_id.to_owned()));
    }

    let arts_root = control_plane_root.join("arts");
    if !arts_root.is_dir() {
        return Err(ArtInstallError::InvalidPackage(format!(
            "Art `{art_id}` is not installed"
        )));
    }
    let mut publisher_matches = Vec::new();
    for entry in std::fs::read_dir(&arts_root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || metadata_has_link_semantics(&entry.metadata()?) {
            continue;
        }
        let Some(publisher) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !loom_protocol::is_safe_publisher_id(&publisher) {
            continue;
        }
        let candidate = entry.path().join(art_id);
        if plain_uninstall_directory(&candidate)? {
            publisher_matches.push(candidate);
        }
    }
    match publisher_matches.len() {
        0 => Err(ArtInstallError::InvalidPackage(format!(
            "Art `{art_id}` is not installed"
        ))),
        1 => Ok(publisher_matches.remove(0)),
        _ => Err(ArtInstallError::InvalidPackage(format!(
            "Art id `{art_id}` is installed by multiple publishers; use a publisher-qualified id"
        ))),
    }
}

pub fn uninstall_art_package(
    control_plane_root: &Path,
    art_id: &str,
    tool_registry: &ToolRegistry,
) -> Result<(), ArtInstallError> {
    if !is_safe_art_reference(art_id) {
        return Err(ArtInstallError::InvalidArtId(art_id.to_owned()));
    }
    let _commit = core::ART_PACKAGE_COMMIT
        .lock()
        .map_err(|_| ArtInstallError::Registry("lock Art uninstall commit".into()))?;
    let tool = tool_registry
        .get_tool(art_id)
        .map_err(|error| ArtInstallError::Registry(error.to_string()))?;
    let arts_root = control_plane_root.join("arts");
    plain_uninstall_directory(&arts_root)?;
    let legacy = tool
        .as_ref()
        .is_some_and(|tool| is_legacy_local_workflow_art(tool, art_id));
    let art_root = if legacy {
        arts_root.join(art_id)
    } else {
        let root = resolve_art_root_for_uninstall(control_plane_root, art_id, tool.as_ref())?;
        if let Some(publisher_root) = root.parent() {
            plain_uninstall_directory(publisher_root)?;
        }
        root
    };
    let tombstone = if plain_uninstall_directory(&art_root)? {
        let prefix = if legacy {
            check_legacy_art_layout(&art_root)?;
            LEGACY_ART_UNINSTALL_PREFIX
        } else {
            ART_UNINSTALL_TOMBSTONE_PREFIX
        };
        let tombstone = uninstall_tombstone_path(&art_root, prefix)?;
        std::fs::rename(&art_root, &tombstone)?;
        Some(tombstone)
    } else {
        None
    };
    if let Err(error) = tool_registry.delete_tool(art_id) {
        if let Some(tombstone) = &tombstone {
            let _ = std::fs::rename(tombstone, &art_root);
        }
        return Err(ArtInstallError::Registry(error.to_string()));
    }
    if let Some(tombstone) = tombstone {
        remove_tree(&tombstone)?;
    }
    Ok(())
}
