//! Resolve a trusted Art dependency graph without overwriting installed prerequisites.
use super::*;
use crate::asset_library::candidates::{load_dependency, DependencyKind, DownloadedDependency};
use loom_tool_registry::install::{
    install_trusted_asset_library_art, plan_trusted_art_dependencies,
    verify_trusted_art_dependency, TrustedArtDependencyPlan, TrustedArtSelection,
};
use semver::VersionReq;

const MAX_DEPTH: usize = 8;
const MAX_EDGES: usize = 32;

pub(super) struct Installer<'a> {
    pub root: &'a Path,
    pub servers: &'a SharedMcpServerStore,
    pub tools: &'a ToolRegistry,
    pub frameworks: &'a FrameworkRegistry,
    pub workflows: &'a WorkflowStore,
    pub bridge: &'a SharedOtterBridgeRuntime,
}

type Response = (u16, String);
type LoadResult = crate::naccount::Result<DownloadedDependency>;

struct Walk {
    visiting: BTreeSet<String>,
    remaining_edges: usize,
}

impl Installer<'_> {
    pub(super) fn install(&self, bytes: &[u8], plan: TrustedArtDependencyPlan) -> Result<Response> {
        self.install_from_sources(
            bytes,
            plan,
            |kind, id, range| load_dependency(self.root, kind, id, range),
            asset_library::frameworks::load,
        )
    }

    #[cfg(all(
        test,
        windows,
        any(not(feature = "scoped-tests"), feature = "test-cloud")
    ))]
    pub(super) fn install_from(
        &self,
        bytes: &[u8],
        plan: TrustedArtDependencyPlan,
        load: impl FnMut(DependencyKind, &str, &VersionReq) -> LoadResult,
    ) -> Result<Response> {
        self.install_from_sources(bytes, plan, load, |_| {
            panic!("unexpected framework download")
        })
    }

    pub(super) fn install_from_sources(
        &self,
        bytes: &[u8],
        plan: TrustedArtDependencyPlan,
        mut load: impl FnMut(DependencyKind, &str, &VersionReq) -> LoadResult,
        mut fetch_framework: impl FnMut(&str) -> crate::naccount::Result<Vec<u8>>,
    ) -> Result<Response> {
        let mut walk = Walk {
            visiting: BTreeSet::new(),
            remaining_edges: MAX_EDGES,
        };
        self.install_one(
            bytes,
            plan,
            false,
            &mut load,
            &mut fetch_framework,
            &mut walk,
        )
    }

    fn install_one(
        &self,
        bytes: &[u8],
        plan: TrustedArtDependencyPlan,
        dependency_only: bool,
        load: &mut impl FnMut(DependencyKind, &str, &VersionReq) -> LoadResult,
        fetch_framework: &mut impl FnMut(&str) -> crate::naccount::Result<Vec<u8>>,
        walk: &mut Walk,
    ) -> Result<Response> {
        if walk.visiting.len() >= MAX_DEPTH {
            return dependency_error(
                409,
                "asset_library_dependency_depth",
                &plan.qualified_id,
                None,
            );
        }
        let count = plan.dependencies.arts.len()
            + plan.dependencies.mcp_servers.len()
            + plan.dependencies.capabilities.len();
        let Some(remaining) = walk.remaining_edges.checked_sub(count) else {
            return dependency_error(
                409,
                "asset_library_dependency_budget",
                &plan.qualified_id,
                None,
            );
        };
        walk.remaining_edges = remaining;
        // The parent checks its references before making catalog requests.
        walk.visiting.insert(plan.qualified_id.clone());
        for id in &plan.dependencies.arts {
            if walk.visiting.contains(id) {
                return dependency_error(409, "asset_library_dependency_cycle", id, None);
            }
        }
        for id in &plan.dependencies.arts {
            let response = self.install_child(id, load, fetch_framework, walk)?;
            if let Some(response) = response {
                return Ok(response);
            }
        }
        if let Some(response) = self.prepare_framework(&plan, fetch_framework)? {
            return Ok(response);
        }
        if let Some(response) = asset_library_capability_dependencies::prepare(
            self.root,
            self.bridge,
            &plan.dependencies.capabilities,
            |id, range| load(DependencyKind::Capability, id, range),
        )? {
            return Ok(response);
        }
        let response = asset_library_dependencies::install_with_mcp_from(
            self.root,
            self.servers,
            &plan.dependencies.mcp_servers,
            |id, range| load(DependencyKind::Mcp, id, range),
            || {
                let result = install_trusted_asset_library_art(
                    bytes,
                    self.root,
                    self.frameworks,
                    self.tools,
                    TrustedArtSelection {
                        qualified_id: &plan.qualified_id,
                        version: &plan.version,
                        dependency_only,
                    },
                );
                finish_art_install(result, self.tools, self.workflows, self.bridge)
            },
        )?;
        walk.visiting.remove(&plan.qualified_id);
        Ok(response)
    }

    fn prepare_framework(
        &self,
        plan: &TrustedArtDependencyPlan,
        fetch: &mut impl FnMut(&str) -> crate::naccount::Result<Vec<u8>>,
    ) -> Result<Option<Response>> {
        let reference = plan
            .dependencies
            .framework
            .as_deref()
            .context("trusted Art plan has no framework reference")?;
        let range = plan
            .dependencies
            .framework_version
            .as_deref()
            .map(VersionReq::parse)
            .transpose()?
            .unwrap_or(VersionReq::STAR);
        let failure = |status, code| {
            structured_error(status, json!({
                "code": code, "message": code, "dependencyId": reference, "dependencyKind":"framework"
            })).map(Some)
        };
        match self
            .frameworks
            .inspect_trusted_art_framework(&plan.qualified_id, reference, &range)
        {
            Ok(Some(_)) => return Ok(None),
            Ok(None) => (),
            Err(_) => return failure(409, "asset_library_framework_dependency_conflict"),
        }
        let Some((id, identity)) = asset_library::frameworks::official_framework(reference) else {
            return failure(404, "asset_library_framework_unavailable");
        };
        let bytes = match fetch(id) {
            Ok(bytes) => bytes,
            Err(error) => return failure(error.status, error.code),
        };
        match self
            .frameworks
            .install_trusted_dependency(&bytes, reference, identity, &range)
        {
            Ok(_) => Ok(None),
            Err(_) => failure(409, "asset_library_framework_package_rejected"),
        }
    }

    /// Returns only failures; successful children and immutable local reuse both continue the walk.
    fn install_child(
        &self,
        id: &str,
        load: &mut impl FnMut(DependencyKind, &str, &VersionReq) -> LoadResult,
        fetch_framework: &mut impl FnMut(&str) -> crate::naccount::Result<Vec<u8>>,
        walk: &mut Walk,
    ) -> Result<Option<Response>> {
        if let Some(installed) = self.tools.get_tool(id)? {
            return if installed.enabled
                && verify_trusted_art_dependency(self.root, &installed, self.frameworks).is_ok()
            {
                Ok(None)
            } else {
                let code = if installed.enabled {
                    "asset_library_dependency_invalid"
                } else {
                    "asset_library_dependency_disabled"
                };
                Ok(Some(dependency_error(409, code, id, None)?))
            };
        }
        if walk.visiting.len() >= MAX_DEPTH {
            return Ok(Some(dependency_error(
                409,
                "asset_library_dependency_depth",
                id,
                None,
            )?));
        }
        // Art dependencies currently only specify identity. Stars select the latest stable version.
        let package = match load(DependencyKind::Art, id, &VersionReq::STAR) {
            Ok(pair) => pair,
            Err(error) => return Ok(Some(dependency_error(error.status, error.code, id, None)?)),
        };
        let plan = match plan_trusted_art_dependencies(&package.bytes, self.root) {
            Ok(plan)
                if matches!(package.kind, DependencyKind::Art)
                    && plan.qualified_id == id
                    && plan.version == package.version =>
            {
                plan
            }
            _ => {
                return Ok(Some(dependency_error(
                    400,
                    "asset_library_dependency_package_rejected",
                    id,
                    None,
                )?))
            }
        };
        let (status, body) =
            self.install_one(&package.bytes, plan, true, load, fetch_framework, walk)?;
        if status < 400 {
            return Ok(None);
        }
        let nested = serde_json::from_str::<Value>(&body)?;
        if nested["error"]["dependencyKind"].is_string() {
            return Ok(Some((status, body)));
        }
        Ok(Some(dependency_error(
            status,
            "asset_library_dependency_install_rejected",
            id,
            nested["error"]["code"].as_str(),
        )?))
    }
}

fn dependency_error(
    status: u16,
    code: &str,
    id: &str,
    host_code: Option<&str>,
) -> Result<Response> {
    structured_error(
        status,
        json!({
            "code": code, "message": code, "dependencyId": id, "dependencyKind":"art",
            "hostCode": host_code,
        }),
    )
}
