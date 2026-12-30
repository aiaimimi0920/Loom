//! Integrates with the current Workers API; never reuses the legacy Art-store protocol or auto-executes remote payloads.
mod aria2;
mod aria2_native;
mod aria2_portable;
mod download;
mod download_control;
pub(crate) use aria2::cleanup as cleanup_download_engine_dir;
pub(crate) use aria2_native::{
    native_available as native_download_engine_available, State as DownloadEngineState,
    Task as DownloadEngineTask,
};
pub(crate) fn start_engine_download(
    client: reqwest::blocking::Client,
    url: String,
    directory: std::path::PathBuf,
    expected_or_max: u64,
    timeout: Duration,
    state: std::sync::Arc<DownloadEngineState>,
) -> std::result::Result<(aria2_relay::Relay, DownloadEngineTask, &'static str), &'static str> {
    let max_bytes = if expected_or_max == 0 {
        32 * 1024 * 1024 * 1024
    } else {
        expected_or_max
    };
    let relay = aria2_relay::Relay::start_model_stream(client, url, max_bytes, timeout)
        .map_err(|_| "could not start download engine relay")?;
    let (task, engine) = if aria2_native::native_available() {
        (
            aria2_native::start_with_timeout(
                relay.url.clone(),
                directory,
                expected_or_max,
                timeout,
                state,
            ),
            "libaria2",
        )
    } else {
        (
            aria2_portable::start_with_timeout(
                relay.url.clone(),
                directory,
                expected_or_max,
                timeout,
                state,
            ),
            "loom-engine",
        )
    };
    let task = task.map_err(|_| "download engine is busy or unavailable")?;
    Ok((relay, task, engine))
}
pub(crate) fn shutdown_download_engine() {
    aria2_native::shutdown();
}
pub(crate) fn cancel_account_downloads(root: &Path) {
    download_control::cancel_root(root);
}
pub(crate) mod application;
mod aria2_relay;
pub(crate) mod candidates;
pub(crate) mod frameworks;
mod install;
pub(crate) mod publish;
use crate::naccount::{access_token, error, Result};
#[cfg(test)]
pub(crate) use install::prepare_trial_install;
pub(crate) use install::{prepare_install, InstallPackage};
#[cfg(all(
    test,
    windows,
    any(not(feature = "scoped-tests"), feature = "test-cloud")
))]
#[path = "asset_library/official_art_trial.rs"]
mod official_art_trial;
use loom_security::network::{secure_client, OutboundPolicy};
#[cfg(all(
    test,
    windows,
    any(not(feature = "scoped-tests"), feature = "test-cloud")
))]
pub(crate) use official_art_trial::OfficialArtTrial;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{io::Read, path::Path, time::Duration};

pub(crate) const ORIGIN: &str = "https://assetlibrary.aiaimimi.com";
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    #[serde(default)]
    operation_id: String,
    #[serde(default)]
    after: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    section: String,
    #[serde(default)]
    space: String,
    #[serde(default)]
    q: String,
    #[serde(default)]
    latest: bool,
    #[serde(default)]
    title: String,
    #[serde(default)]
    resource_id: String,
}
fn route(
    action: &str,
    input: &Input,
) -> Result<(reqwest::Method, reqwest::Url, Option<Value>, bool)> {
    let (method, path, body, private) = match action {
        "catalog" => (reqwest::Method::GET, "/v1/catalog", None, false),
        "resources" => (reqwest::Method::GET, "/v1/me/resources", None, true),
        "library" => (reqwest::Method::GET, "/v1/me/library", None, true),
        "create" => {
            if uuid::Uuid::parse_str(&input.operation_id).is_err() {
                return Err(error(400, "asset_library_operation_required"));
            }
            if !matches!(
                input.kind.as_str(),
                "art" | "capability" | "application" | "mcp"
            ) || input.title.trim().is_empty()
                || input.title.chars().count() > 200
                || input.title.chars().any(char::is_control)
            {
                return Err(error(400, "asset_library_resource_invalid"));
            }
            (
                reqwest::Method::POST,
                "/v1/resources",
                Some(json!({"kind":input.kind, "title":input.title.trim()})),
                true,
            )
        }
        _ => return Err(error(404, "asset_library_route_unknown")),
    };
    let mut url = reqwest::Url::parse(&format!("{ORIGIN}{path}")).expect("fixed service");
    if !input.resource_id.is_empty() {
        let id = uuid::Uuid::parse_str(&input.resource_id)
            .map_err(|_| error(400, "asset_library_resource_invalid"))?;
        if !matches!(action, "catalog" | "library")
            || id.get_version_num() != 4
            || id.to_string() != input.resource_id
        {
            return Err(error(400, "asset_library_resource_invalid"));
        }
        url.query_pairs_mut()
            .append_pair("resourceId", &input.resource_id);
    }
    if method == reqwest::Method::GET {
        url.query_pairs_mut().append_pair("limit", "20");
        if !input.after.is_empty() {
            if input.after.len() > 512 {
                return Err(error(400, "asset_library_cursor_invalid"));
            }
            url.query_pairs_mut().append_pair("after", &input.after);
        }
        if matches!(action, "catalog" | "library") {
            if !input.kind.is_empty() {
                if !matches!(
                    input.kind.as_str(),
                    "art" | "capability" | "application" | "mcp"
                ) {
                    return Err(error(400, "asset_library_request_invalid"));
                }
                url.query_pairs_mut().append_pair("kind", &input.kind);
            }
            if !input.section.is_empty() {
                if !matches!(input.section.as_str(), "applications" | "loom" | "assets") {
                    return Err(error(400, "asset_library_request_invalid"));
                }
                url.query_pairs_mut().append_pair("section", &input.section);
            }
            if !input.space.is_empty() {
                if !matches!(
                    input.space.as_str(),
                    "general" | "loom" | "otter" | "framelab"
                ) {
                    return Err(error(400, "asset_library_request_invalid"));
                }
                url.query_pairs_mut().append_pair("space", &input.space);
            }
            let trimmed_q = input.q.trim();
            if !trimmed_q.is_empty() {
                if trimmed_q.chars().count() > 100 || trimmed_q.chars().any(char::is_control) {
                    return Err(error(400, "asset_library_request_invalid"));
                }
                url.query_pairs_mut().append_pair("q", trimmed_q);
            }
            if input.latest {
                url.query_pairs_mut().append_pair("latest", "1");
            }
        }
    }
    Ok((method, url, body, private))
}
pub(crate) fn handle(root: &Path, action: &str, body: &str) -> Result<Value> {
    if body.len() > 4096 {
        return Err(error(413, "asset_library_request_budget"));
    }
    if action == "download" {
        return download::handle(root, body);
    }
    if action == "download-control" {
        return download_control::handle(root, body);
    }
    let input: Input =
        serde_json::from_str(body).map_err(|_| error(400, "asset_library_request_invalid"))?;
    let (method, url, body, private) = route(action, &input)?;
    let client = client()?;
    let mut request = client.request(method, url);
    if private {
        request = request.bearer_auth(access_token(root)?);
    }
    if let Some(body) = body {
        request = request
            .json(&body)
            .header("Idempotency-Key", &input.operation_id);
    }
    let value = json_response(request)?;
    if action != "create" && !value["items"].is_array() {
        return Err(error(502, "asset_library_response_invalid"));
    }
    Ok(value)
}
fn client() -> Result<reqwest::blocking::Client> {
    secure_client(
        "Loom-AssetLibrary/1",
        Duration::from_secs(15),
        OutboundPolicy {
            allow_http_loopback: false,
            allow_private_networks: false,
            allowed_domains: vec![],
            max_redirects: 0,
        },
    )
    .map_err(|_| error(503, "asset_library_unavailable"))
}
fn json_response(request: reqwest::blocking::RequestBuilder) -> Result<Value> {
    let response = request
        .send()
        .map_err(|_| error(503, "asset_library_unavailable"))?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    response
        .take(262145)
        .read_to_end(&mut bytes)
        .map_err(|_| error(503, "asset_library_unavailable"))?;
    if bytes.len() > 262144 {
        return Err(error(502, "asset_library_response_invalid"));
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| error(502, "asset_library_response_invalid"))?;
    if !(200..300).contains(&status) {
        let code = match value["error"].as_str() {
            Some("SCANNER_CLOUD_NOT_VALIDATED") => "asset_library_distribution_unavailable",
            Some("NATIVE_CLIENT_NOT_CONFIGURED") => "asset_library_native_client_not_configured",
            _ if status == 401 => "naccount_login_required",
            _ => "asset_library_request_rejected",
        };
        return Err(error(status, code));
    }
    Ok(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn asset_library_uses_current_contract_and_preserves_cursor() {
        let input = Input {
            after: "opaque+cursor".into(),
            ..Default::default()
        };
        let (_, url, _, private) = route("resources", &input).unwrap();
        assert_eq!(url.path(), "/v1/me/resources");
        assert!(private);
        assert!(url
            .query_pairs()
            .any(|(k, v)| k == "after" && v == "opaque+cursor"));
        for kind in ["art", "capability", "application", "mcp"] {
            assert!(route(
                "create",
                &Input {
                    operation_id: uuid::Uuid::new_v4().to_string(),
                    kind: kind.into(),
                    title: "Test Resource".into(),
                    ..Default::default()
                }
            )
            .is_ok());
        }
        assert!(route("create", &Input::default()).is_err());
        assert!(route("install", &Input::default()).is_err());
    }
    #[test]
    fn asset_library_update_filter_is_bound_to_resource_identity() {
        let mut input = Input {
            resource_id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        };
        for action in ["catalog", "library"] {
            let (_, url, _, _) = route(action, &input).unwrap();
            assert!(url
                .query_pairs()
                .any(|(key, value)| key == "resourceId" && value == input.resource_id));
        }
        assert!(route("resources", &input).is_err());
        input.resource_id = "not-an-id".into();
        assert!(route("library", &input).is_err());
    }
    #[test]
    fn asset_library_catalog_forwards_loom_store_filters_and_latest_dedup() {
        let (_, url, _, private) = route(
            "catalog",
            &Input {
                section: "loom".into(),
                kind: "art".into(),
                q: "color".into(),
                latest: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!private);
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert!(pairs.contains(&("section".into(), "loom".into())));
        assert!(pairs.contains(&("kind".into(), "art".into())));
        assert!(pairs.contains(&("q".into(), "color".into())));
        assert!(pairs.contains(&("latest".into(), "1".into())));
        assert!(route(
            "catalog",
            &Input {
                section: "invalid".into(),
                ..Default::default()
            }
        )
        .is_err());
    }
}
