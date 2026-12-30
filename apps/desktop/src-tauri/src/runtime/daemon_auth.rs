//! Local daemon authentication and control-plane paths.

use super::*;

pub(super) fn desktop_control_plane_root() -> PathBuf {
    std::env::var_os("LOOM_CONTROL_PLANE_ROOT")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| loom_local_data::resolve_portable_root(&exe).ok().flatten())
                .map(|portable| portable.join("control-plane"))
        })
        .or_else(|| {
            std::env::var_os("APPDATA")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .map(|root| root.join("Loom").join("control-plane"))
        })
        .unwrap_or_else(|| PathBuf::from(".runtime").join("loom").join("control-plane"))
}

pub(super) fn normalize_daemon_auth_token(value: &str, source: &str) -> Result<String, String> {
    let token = value.trim();
    if token.is_empty() {
        return Err(format!("Loom local service auth token is empty: {source}"));
    }
    if token.len() > 4096 || token.bytes().any(|byte| byte <= b' ' || byte == 0x7f) {
        return Err(format!(
            "Loom local service auth token format is invalid: {source}"
        ));
    }
    Ok(token.to_owned())
}

pub(super) fn daemon_auth_token_for(base_url: &str) -> Result<Option<String>, String> {
    daemon_request_auth_token_for(base_url, false)
}

pub(super) fn daemon_request_auth_token_for(
    base_url: &str,
    local_only: bool,
) -> Result<Option<String>, String> {
    let profile = connection_store().load_profile()?;
    if profile.mode == loom_local_data::ConnectionMode::Remote {
        if local_only {
            return Err("Orch requires a local Loom daemon.".to_owned());
        }
        return connection_store().load_remote_token_for(base_url);
    }
    // Never attach the local administrator bearer to an arbitrary remote destination.
    let target = loom_local_data::parse_loom_endpoint_url(base_url, false)?;
    let configured =
        loom_local_data::parse_loom_endpoint_url(&configured_local_daemon_url(), false)?;
    if target.origin() != configured.origin() {
        return Err("Loom connection changed; reload before sending this request.".to_owned());
    }
    if let Some(value) = std::env::var_os("LOOM_DAEMON_TOKEN").filter(|value| !value.is_empty()) {
        return normalize_daemon_auth_token(&value.to_string_lossy(), "LOOM_DAEMON_TOKEN")
            .map(Some);
    }
    let path = desktop_control_plane_root().join(DAEMON_AUTH_TOKEN_FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "Failed to inspect Loom local service auth token {}: {error}",
            path.display()
        )),
        Ok(_) => {
            let value = read_bounded_utf8_file(&path, 8192, "Loom local service auth token")?;
            normalize_daemon_auth_token(&value, &format!("{}", path.display())).map(Some)
        }
    }
}

pub(super) fn settings_url_with_daemon_token(url: &str) -> String {
    if is_remote_connection_mode() {
        return url.to_owned();
    }
    let Some((origin, _)) = url
        .trim()
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('/'))
    else {
        return url.to_owned();
    };
    let Ok(Some(token)) = daemon_auth_token_for(&format!("http://{origin}")) else {
        return url.to_owned();
    };
    format!("{url}?token={}", percent_encode_path_segment(&token))
}
