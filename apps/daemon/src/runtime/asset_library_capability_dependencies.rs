//! Capability dependencies are installed inert; approval and enablement are separate.
use super::*;
use crate::asset_library::candidates::{DependencyKind, DownloadedDependency};
use loom_tool_registry::capability::{
    install_trusted_capability_dependency, CapabilityPluginRegistry,
};
use loom_tool_registry::framework::ArtCapabilityDependency;
use loom_tool_registry::install::inspect_installed_capability_dependency;
use semver::VersionReq;

pub(super) fn prepare(
    root: &Path,
    bridge: &SharedOtterBridgeRuntime,
    dependencies: &[ArtCapabilityDependency],
    mut load: impl FnMut(&str, &VersionReq) -> crate::naccount::Result<DownloadedDependency>,
) -> Result<Option<(u16, String)>> {
    if dependencies.is_empty() {
        return Ok(None);
    }
    let registry = CapabilityPluginRegistry::new(root);
    for dependency in dependencies {
        let id = &dependency.id;
        let requirement = VersionReq::parse(&dependency.version)?;
        match inspect_installed_capability_dependency(&registry, id, &requirement) {
            Ok(Some(_)) => continue,
            Ok(None) => (),
            Err(_) => {
                return dependency_error(409, "asset_library_dependency_invalid", id, None);
            }
        }
        let package = match load(id, &requirement) {
            Ok(pair) => pair,
            Err(error) => return dependency_error(error.status, error.code, id, None),
        };
        if !matches!(package.kind, DependencyKind::Capability)
            || !requirement.matches(&package.version)
        {
            return dependency_error(400, "asset_library_dependency_package_rejected", id, None);
        }
        let installed = {
            let _guard = capability_plugin_operation_lock()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // A manual install may have raced the download. Never treat this
            // operation as permission to overwrite the user's selected version.
            match inspect_installed_capability_dependency(&registry, id, &requirement) {
                Ok(Some(_)) => continue,
                Ok(None) => (),
                Err(_) => {
                    return dependency_error(409, "asset_library_dependency_invalid", id, None);
                }
            }
            install_trusted_capability_dependency(&package.bytes, &registry, id, &package.version)
        };
        match installed {
            Ok(_) => broadcast_otter_bridge_json(bridge, capabilities_updated_event()),
            Err(error) => {
                let (status, body) = capability_error_response(error)?;
                let body: Value = serde_json::from_str(&body)?;
                return dependency_error(
                    status,
                    "asset_library_dependency_install_rejected",
                    id,
                    body.pointer("/error/code").and_then(Value::as_str),
                );
            }
        }
    }
    Ok(None)
}

fn dependency_error(
    status: u16,
    code: &str,
    id: &str,
    host_code: Option<&str>,
) -> Result<Option<(u16, String)>> {
    structured_error(
        status,
        json!({
            "code": code, "message": code, "dependencyId": id, "dependencyKind":"capability",
            "hostCode": host_code,
        }),
    )
    .map(Some)
}
