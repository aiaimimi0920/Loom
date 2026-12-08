//! Bounded transport from the first-party framework distribution, not UGC.
use super::{client, error, Read, Result, ORIGIN};
use loom_tool_registry::framework::FRAMEWORK_PACKAGE_MAX_BYTES;

pub(crate) fn official_framework(reference: &str) -> Option<(&'static str, &'static str)> {
    match reference {
        "process" | "neuro.official/process" => Some(("process", "neuro.official/process")),
        "cloud_api" | "neuro.official/cloud_api" => Some(("cloud_api", "neuro.official/cloud_api")),
        "mcp" | "neuro.official/mcp" => Some(("mcp", "neuro.official/mcp")),
        "workflow" | "neuro.official/workflow" => Some(("workflow", "neuro.official/workflow")),
        _ => None,
    }
}

pub(crate) fn load(framework: &str) -> Result<Vec<u8>> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err(error(409, "asset_library_framework_platform_unsupported"));
    }
    let (id, _) = official_framework(framework)
        .ok_or_else(|| error(404, "asset_library_framework_unavailable"))?;
    download_release_zip(
        &format!("/v1/catalog/loom-frameworks/windows-x64/{id}.zip"),
        FRAMEWORK_PACKAGE_MAX_BYTES,
        "asset_library_framework_unavailable",
    )
}

pub(super) fn download_release_zip(
    path: &str,
    max_bytes: u64,
    not_found: &'static str,
) -> Result<Vec<u8>> {
    fetch_release_zip(
        client()?.get(format!("{ORIGIN}{path}")),
        max_bytes,
        not_found,
    )
}

pub(super) fn fetch_release_zip(
    request: reqwest::blocking::RequestBuilder,
    max_bytes: u64,
    not_found: &'static str,
) -> Result<Vec<u8>> {
    let response = request
        .timeout(std::time::Duration::from_secs(75))
        .send()
        .map_err(|_| error(503, "asset_library_unavailable"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(match status {
            404 => error(404, not_found),
            429 => error(429, "asset_library_unavailable"),
            _ => error(502, "asset_library_release_download_failed"),
        });
    }
    if response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|header| header.to_str().ok())
        != Some("application/zip")
    {
        return Err(error(502, "asset_library_release_response_invalid"));
    }
    read_bundle(max_bytes, response.content_length(), response)
}

fn read_bundle(max_bytes: u64, length: Option<u64>, input: impl Read) -> Result<Vec<u8>> {
    let bad_response = || error(502, "asset_library_release_response_invalid");
    let length = length
        .filter(|length| (1..=max_bytes).contains(length))
        .ok_or_else(bad_response)?;
    let mut bytes = Vec::new();
    input
        .take(length + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| bad_response())?;
    if bytes.len() as u64 != length {
        return Err(bad_response());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_library_framework_download_requires_exact_bounded_bytes() {
        assert_eq!(
            read_bundle(FRAMEWORK_PACKAGE_MAX_BYTES, Some(3), &b"zip"[..]).unwrap(),
            b"zip"
        );
        for size in [
            None,
            Some(0),
            Some(2),
            Some(4),
            Some(FRAMEWORK_PACKAGE_MAX_BYTES + 1),
        ] {
            assert!(read_bundle(FRAMEWORK_PACKAGE_MAX_BYTES, size, &b"zip"[..]).is_err());
        }
        assert_eq!(
            official_framework("process"),
            official_framework("neuro.official/process")
        );
        for unsafe_ref in [
            "publisher.test/process",
            "https://example.test/x",
            "neuro.official/../mcp",
        ] {
            assert!(official_framework(unsafe_ref).is_none());
        }
    }
}
