//! The installer can only plan automatic dependency actions from a trusted Art.
use super::*;
use crate::framework::{framework_id_for_execution, ArtDependencies};
use crate::install::staging::stage_art;

const MAX_DECLARED_DEPENDENCIES: usize = 32;

#[derive(Debug)]
pub struct TrustedArtDependencyPlan {
    pub qualified_id: String,
    pub version: semver::Version,
    pub dependencies: ArtDependencies,
}

/// Verifies archive layout, manifest identity and publisher trust without installing
/// the Art, invoking a framework, resolving binaries, or making network requests.
pub fn plan_trusted_art_dependencies(
    zip_bytes: &[u8],
    control_plane_root: &Path,
) -> Result<TrustedArtDependencyPlan, ArtInstallError> {
    let staged = stage_art(
        zip_bytes,
        control_plane_root,
        ArtInstallSource::ExternalPackage,
    )?;
    trusted_plan(staged, true)?
        .ok_or_else(|| ArtInstallError::InvalidPackage("no trusted Art dependency plan".into()))
}

/// A permissive local policy can allow legacy installs, but not remote dependency actions.
pub fn plan_asset_library_art_dependencies(
    zip_bytes: &[u8],
    control_plane_root: &Path,
) -> Result<Option<TrustedArtDependencyPlan>, ArtInstallError> {
    let staged = stage_art(
        zip_bytes,
        control_plane_root,
        ArtInstallSource::ExternalPackage,
    )?;
    trusted_plan(staged, false)
}

pub fn verify_installed_trusted_mcp_dependency(
    root: &Path,
    server: &loom_mcp::McpServerConfig,
) -> Result<(), ArtInstallError> {
    let package = server.package.as_ref().ok_or_else(|| {
        ArtInstallError::InvalidPackage("MCP dependency is not package backed".into())
    })?;
    let package_dir = verify_active_mcp_package(root, package)?;
    loom_mcp::package::verify_trusted_dependency(root, server, &package_dir)
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))
}

fn trusted_plan(
    staged: crate::install::staging::StagedArt,
    require_trusted: bool,
) -> Result<Option<TrustedArtDependencyPlan>, ArtInstallError> {
    if let Err(error) =
        loom_plugin_security::TrustPolicy::RequireTrusted.enforce(staged.trust_status)
    {
        return if require_trusted || staged.qualified_id.starts_with("neuro.official/") {
            Err(ArtInstallError::InvalidPackage(error.to_string()))
        } else {
            Ok(None)
        };
    }
    let dependencies = automatic_dependencies(&staged.tool)?;
    let version = semver::Version::parse(required_art_package_version(&staged.security)?)
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
    Ok(Some(TrustedArtDependencyPlan {
        qualified_id: staged.qualified_id,
        version,
        dependencies,
    }))
}

fn automatic_dependencies(tool: &ToolDefinition) -> Result<ArtDependencies, ArtInstallError> {
    let mut dependencies: ArtDependencies = match tool
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get("dependencies"))
    {
        Some(declared) => {
            let fields = declared.as_object().ok_or_else(|| {
                ArtInstallError::InvalidPackage(
                    "invalid Art dependencies: expected an object".into(),
                )
            })?;
            if fields.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "framework"
                        | "frameworkVersion"
                        | "binaries"
                        | "arts"
                        | "mcpServers"
                        | "capabilities"
                )
            }) {
                return Err(ArtInstallError::InvalidPackage(
                    "invalid Art dependencies: unsupported declaration".into(),
                ));
            }
            serde_json::from_value(declared.clone()).map_err(|error| {
                ArtInstallError::InvalidPackage(format!("invalid Art dependencies: {error}"))
            })?
        }
        None => ArtDependencies::default(),
    };
    if dependencies.arts.len()
        + dependencies.mcp_servers.len()
        + dependencies.binaries.len()
        + dependencies.capabilities.len()
        > MAX_DECLARED_DEPENDENCIES
    {
        return Err(ArtInstallError::InvalidPackage(
            "Art dependency count exceeds the automatic install limit".to_owned(),
        ));
    }
    let execution_framework = framework_id_for_execution(&tool.execution);
    let framework = dependencies
        .framework
        .get_or_insert_with(|| execution_framework.to_owned());
    if !is_safe_art_reference(framework) {
        return Err(ArtInstallError::InvalidPackage(
            "invalid Art framework identity".to_owned(),
        ));
    }
    if framework != execution_framework {
        return Err(ArtInstallError::InvalidPackage(
            "Art dependency framework must match its execution framework".to_owned(),
        ));
    }
    if let Some(version) = &dependencies.framework_version {
        check_version_requirement(framework, version)?;
    }
    let mut art_ids = std::collections::BTreeSet::new();
    for reference in &dependencies.arts {
        if !reference.contains('/') || !is_safe_art_reference(reference) {
            return Err(ArtInstallError::InvalidPackage(format!(
                "automatic Art dependency `{reference}` must be publisher-qualified"
            )));
        }
        if !art_ids.insert(reference) {
            return Err(ArtInstallError::InvalidPackage(format!(
                "Art dependency `{reference}` is declared more than once"
            )));
        }
    }
    let mut mcp_ids = std::collections::BTreeSet::new();
    for dependency in &dependencies.mcp_servers {
        if split_mcp_package_identity(&dependency.id).is_none() {
            return Err(ArtInstallError::InvalidPackage(format!(
                "automatic MCP dependency `{}` must be publisher-qualified",
                dependency.id
            )));
        }
        if !mcp_ids.insert(&dependency.id) {
            return Err(ArtInstallError::InvalidPackage(format!(
                "MCP dependency `{}` is declared more than once",
                dependency.id
            )));
        }
        check_version_requirement(&dependency.id, &dependency.version)?;
    }
    validate_mcp_execution_dependency(tool, &dependencies.mcp_servers)?;
    capability_requirements(&dependencies.capabilities)?;
    Ok(dependencies)
}

fn check_version_requirement(id: &str, version: &str) -> Result<(), ArtInstallError> {
    semver::VersionReq::parse(version).map_err(|error| {
        ArtInstallError::InvalidPackage(format!(
            "invalid version requirement for dependency `{id}`: {error}"
        ))
    })?;
    Ok(())
}
