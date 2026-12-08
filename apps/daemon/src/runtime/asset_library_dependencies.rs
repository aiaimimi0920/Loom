//! Host-side dependency preparation; never replaces an existing MCP configuration.
use super::*;
use crate::asset_library::candidates::{DependencyKind, DownloadedDependency};
use loom_tool_registry::framework::ArtMcpServerDependency;
use loom_tool_registry::install::verify_installed_trusted_mcp_dependency;
use semver::{Version, VersionReq};

struct DependencyError {
    status: u16,
    code: &'static str,
    host_code: Option<Value>,
}

impl DependencyError {
    fn new(status: u16, code: &'static str) -> Self {
        Self {
            status,
            code,
            host_code: None,
        }
    }

    fn body(self, id: &str) -> (u16, Value) {
        (
            self.status,
            json!({
                "code": self.code, "message": self.code, "dependencyId": id,
                "dependencyKind": "mcp", "hostCode": self.host_code,
            }),
        )
    }
}

fn is_installed<'a>(
    root: &Path,
    servers: impl Iterator<Item = &'a McpServerConfig>,
    id: &str,
    requirement: &VersionReq,
) -> std::result::Result<bool, DependencyError> {
    let mut matched = servers.filter(|server| {
        server
            .package
            .as_ref()
            .is_some_and(|package| package.qualified_id == id)
    });
    let Some(server) = matched.next() else {
        return Ok(false);
    };
    if matched.next().is_some() {
        return Err(DependencyError::new(
            409,
            "asset_library_dependency_conflict",
        ));
    }
    if !server.enabled {
        return Err(DependencyError::new(
            409,
            "asset_library_dependency_disabled",
        ));
    }
    let package = server.package.as_ref().expect("package identity matched");
    let version = Version::parse(&package.version)
        .map_err(|_| DependencyError::new(409, "asset_library_dependency_invalid"))?;
    if !requirement.matches(&version) {
        return Err(DependencyError::new(
            409,
            "asset_library_dependency_version_conflict",
        ));
    }
    verify_installed_trusted_mcp_dependency(root, server)
        .map_err(|_| DependencyError::new(409, "asset_library_dependency_invalid"))?;
    Ok(true)
}

fn prepare_mcp_from(
    root: &Path,
    servers: &SharedMcpServerStore,
    dependencies: &[ArtMcpServerDependency],
    mut load: impl FnMut(&str, &VersionReq) -> crate::naccount::Result<DownloadedDependency>,
) -> Result<std::result::Result<(), (u16, Value)>> {
    let mut missing = Vec::new();
    {
        let snapshot = servers
            .lock()
            .map_err(|_| anyhow::anyhow!("lock MCP server store"))?;
        for dependency in dependencies {
            let requirement = VersionReq::parse(&dependency.version)?;
            match is_installed(root, snapshot.values(), &dependency.id, &requirement) {
                Ok(false) => missing.push((&dependency.id, requirement)),
                Ok(true) => (),
                Err(error) => return Ok(Err(error.body(&dependency.id))),
            }
        }
    }
    for (id, requirement) in missing {
        // Never hold the MCP settings lock across network I/O.
        let package = match load(id, &requirement) {
            Ok(pair) => pair,
            Err(error) => return Ok(Err(DependencyError::new(error.status, error.code).body(id))),
        };
        if !matches!(package.kind, DependencyKind::Mcp) || !requirement.matches(&package.version) {
            return Ok(Err(DependencyError::new(
                400,
                "asset_library_dependency_package_rejected",
            )
            .body(id)));
        }
        let (status, body) = install_mcp_server_bytes(
            &package.bytes,
            servers,
            root,
            &mcp_server_store_path(root),
            Some((id, &package.version)),
        )?;
        if status >= 400 {
            let mut error =
                DependencyError::new(status, "asset_library_dependency_install_rejected");
            error.host_code = serde_json::from_str::<Value>(&body)?
                .pointer("/error/code")
                .cloned();
            return Ok(Err(error.body(id)));
        }
    }
    Ok(Ok(()))
}

pub(super) fn install_with_mcp_from(
    root: &Path,
    servers: &SharedMcpServerStore,
    dependencies: &[ArtMcpServerDependency],
    load: impl FnMut(&str, &VersionReq) -> crate::naccount::Result<DownloadedDependency>,
    install_art: impl FnOnce() -> Result<(u16, String)>,
) -> Result<(u16, String)> {
    if dependencies.is_empty() {
        return install_art();
    }
    if let Err((status, error)) = prepare_mcp_from(root, servers, dependencies, load)? {
        return structured_error(status, error);
    }
    // User edits may have occurred during download. Re-check now and hold the
    // settings lock while the Art installer records the resulting dependency locks.
    let snapshot = servers
        .lock()
        .map_err(|_| anyhow::anyhow!("lock MCP server store"))?;
    for dependency in dependencies {
        let requirement = VersionReq::parse(&dependency.version)?;
        let outcome = is_installed(root, snapshot.values(), &dependency.id, &requirement);
        let error = match outcome {
            Ok(true) => continue,
            Ok(false) => DependencyError::new(409, "asset_library_dependency_missing"),
            Err(error) => error,
        };
        let (status, body) = error.body(&dependency.id);
        return structured_error(status, body);
    }
    install_art()
}
