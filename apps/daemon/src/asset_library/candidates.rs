//! Catalog rows select candidate bytes, not a publisher's trust or installation authority.
use super::{
    client, error, frameworks::download_release_zip, json_response, prepare_install, Result, ORIGIN,
};
use semver::{Version, VersionReq};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{cmp::Ordering, collections::BTreeSet, path::Path};
use uuid::Uuid;

const PAGE_SIZE: usize = 20;
const MAX_PAGES: usize = 8;

pub(crate) struct Candidate {
    publication: Uuid,
    sha256: String,
    pub(crate) version: Version,
}

pub(crate) struct DownloadedDependency {
    pub(crate) version: Version,
    pub(crate) kind: DependencyKind,
    pub(crate) bytes: Vec<u8>,
}

const OFFICIAL_STOCK_MCP: &str = "neuro.official/stock-api";
const STOCK_MCP_VERSION: Version = Version::new(2, 9, 0);
const STOCK_MCP_MAX_BYTES: u64 = 40 * 1024 * 1024;
const STOCK_MCP_RELEASE_PATH: &str =
    "/v1/catalog/loom-mcp-runtimes/windows-x64/stock-api/2.9.0.zip";

fn stock_runtime_release(kind: DependencyKind, id: &str, requirement: &VersionReq) -> bool {
    matches!(kind, DependencyKind::Mcp)
        && id == OFFICIAL_STOCK_MCP
        && *requirement == VersionReq::parse("=2.9.0").expect("fixed stock runtime version")
}

#[derive(Clone, Copy)]
pub(crate) enum DependencyKind {
    Art,
    Capability,
    Mcp,
}

impl DependencyKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Art => "art",
            Self::Capability => "capability",
            Self::Mcp => "mcp",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    id: String,
    kind: String,
    sha256: String,
    loom_package: Metadata,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    qualified_id: String,
    version: String,
}

fn canonical_uuid(value: &str) -> Option<Uuid> {
    Uuid::parse_str(value)
        .ok()
        .filter(|id| id.get_version_num() == 4 && id.to_string() == value)
}

pub(crate) fn load_dependency(
    root: &Path,
    kind: DependencyKind,
    id: &str,
    requirement: &VersionReq,
) -> Result<DownloadedDependency> {
    let mut catalog_client = None;
    load_dependency_from(
        kind,
        id,
        requirement,
        download_release_zip,
        |after| {
            if catalog_client.is_none() {
                catalog_client = Some(client()?);
            }
            catalog_page(catalog_client.as_ref().unwrap(), ORIGIN, kind, id, after)
        },
        |selection| prepare_install(root, &selection.to_string()).map(|package| package.bytes),
    )
}

fn load_dependency_from(
    kind: DependencyKind,
    id: &str,
    requirement: &VersionReq,
    release: impl FnOnce(&str, u64, &'static str) -> Result<Vec<u8>>,
    page: impl FnMut(Option<&str>) -> Result<Value>,
    package: impl FnOnce(Value) -> Result<Vec<u8>>,
) -> Result<DownloadedDependency> {
    if cfg!(all(windows, target_arch = "x86_64")) && stock_runtime_release(kind, id, requirement) {
        return Ok(DownloadedDependency {
            version: STOCK_MCP_VERSION,
            kind,
            bytes: release(
                STOCK_MCP_RELEASE_PATH,
                STOCK_MCP_MAX_BYTES,
                "asset_library_dependency_unavailable",
            )?,
        });
    }
    let candidate = select(kind, id, requirement, page)?;
    Ok(DownloadedDependency {
        version: candidate.version,
        kind,
        bytes: package(json!({
            "publicationId": candidate.publication, "kind": kind.as_str(), "sha256": candidate.sha256
        }))?,
    })
}

fn catalog_page(
    client: &reqwest::blocking::Client,
    origin: &str,
    kind: DependencyKind,
    id: &str,
    after: Option<&str>,
) -> Result<Value> {
    let mut url = reqwest::Url::parse(&format!("{origin}/v1/catalog/loom-packages"))
        .expect("valid AssetLibrary origin");
    url.query_pairs_mut()
        .append_pair("kind", kind.as_str())
        .append_pair("qualifiedId", id)
        .append_pair("limit", &PAGE_SIZE.to_string());
    if let Some(after) = after {
        url.query_pairs_mut().append_pair("after", after);
    }
    json_response(client.get(url))
}

#[cfg(all(
    test,
    windows,
    any(not(feature = "scoped-tests"), feature = "test-cloud")
))]
pub(crate) fn load_trial_dependency(
    trial: &super::OfficialArtTrial,
    kind: DependencyKind,
    id: &str,
    requirement: &VersionReq,
) -> Result<DownloadedDependency> {
    load_dependency_from(
        kind,
        id,
        requirement,
        |path, max, not_found| trial.release(path, max, not_found),
        |after| catalog_page(&trial.client, &trial.origin, kind, id, after),
        |selection| trial.package(selection).map(|package| package.bytes),
    )
}

fn select(
    kind: DependencyKind,
    id: &str,
    requirement: &VersionReq,
    mut page: impl FnMut(Option<&str>) -> Result<Value>,
) -> Result<Candidate> {
    let malformed = || error(502, "asset_library_dependency_catalog_invalid");
    let mut cursor = None::<String>;
    let mut seen = BTreeSet::new();
    let mut selected = None::<Candidate>;
    let mut ambiguous = false;
    for _ in 0..MAX_PAGES {
        let value = page(cursor.as_deref())?;
        let items = value["items"]
            .as_array()
            .filter(|items| items.len() <= PAGE_SIZE)
            .ok_or_else(malformed)?;
        for item in items {
            let row: Row = serde_json::from_value(item.clone()).map_err(|_| malformed())?;
            if row.kind != kind.as_str()
                || row.loom_package.qualified_id != id
                || row.sha256.len() != 64
                || !row
                    .sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(malformed());
            }
            let publication = canonical_uuid(&row.id).ok_or_else(malformed)?;
            let version = Version::parse(&row.loom_package.version).map_err(|_| malformed())?;
            if !requirement.matches(&version) {
                continue;
            }
            match selected
                .as_ref()
                .map(|current| version.cmp_precedence(&current.version))
            {
                Some(Ordering::Equal) => {
                    if let Some(current) = &selected {
                        ambiguous |= row.sha256 != current.sha256 || version != current.version;
                    }
                }
                Some(Ordering::Less) => (),
                _ => {
                    selected = Some(Candidate {
                        publication,
                        sha256: row.sha256,
                        version,
                    });
                    ambiguous = false;
                }
            }
        }
        match value.get("nextAfter") {
            Some(Value::Null) if ambiguous => {
                return Err(error(409, "asset_library_dependency_version_ambiguous"))
            }
            Some(Value::Null) => {
                return selected.ok_or_else(|| error(404, "asset_library_dependency_unavailable"))
            }
            Some(Value::String(next))
                if canonical_uuid(next).is_some() && seen.insert(next.clone()) =>
            {
                cursor = Some(next.clone());
            }
            _ => return Err(malformed()),
        }
    }
    Err(error(502, "asset_library_dependency_catalog_budget"))
}

#[cfg(test)]
#[path = "candidates_tests.rs"]
mod tests;
