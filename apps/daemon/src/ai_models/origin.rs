//! Shorthand Gateway and loopback origin normalization.

use loom_gateway::{classify_gateway_origin, GatewayClientConfig};

use super::ModelError;

/// Expand host/port shorthands without removing untrusted path segments before validation.
pub(crate) fn normalize_gateway_origin(text: &str) -> Result<String, String> {
    if text.is_empty() || text.len() > 512 {
        return Err("gateway base URL is required".into());
    }
    let (scheme, tail) = text
        .split_once("://")
        .map_or((None, text), |(s, t)| (Some(s), t));
    let authority = tail.split('/').next().unwrap_or_default();
    let path = &tail[authority.len()..];
    let host = authority.split(':').next().unwrap_or_default();
    let port_only = authority.strip_prefix(':').unwrap_or(authority);
    let origin = if scheme.is_none()
        && !port_only.is_empty()
        && port_only.bytes().all(|b| b.is_ascii_digit())
    {
        let port: u16 = port_only
            .parse()
            .map_err(|_| "gateway port is out of range".to_owned())?;
        if port == 0 {
            return Err("gateway port is out of range".into());
        }
        format!("http://127.0.0.1:{port}")
    } else if host.eq_ignore_ascii_case("localhost") {
        format!(
            "{}://127.0.0.1{}",
            scheme.unwrap_or("http"),
            &authority[host.len()..]
        )
    } else if let Some(scheme) = scheme {
        format!("{scheme}://{authority}")
    } else {
        let http = format!("http://{authority}");
        if classify_gateway_origin(&http).is_ok() {
            http
        } else {
            format!("https://{authority}")
        }
    };
    classify_gateway_origin(&format!("{origin}{path}")).map_err(|err| err.to_string())?;
    let path = path.trim_end_matches('/');
    let prefix = path.strip_suffix("/v1").unwrap_or(path);
    Ok(format!("{origin}{prefix}"))
}

#[test]
fn gateway_shorthand_respects_host_boundaries_and_transport_policy() {
    for (host, scheme) in [
        ("172.15.0.1", "https"),
        ("172.16.0.1", "http"),
        ("172.31.0.1", "http"),
        ("172.32.0.1", "https"),
        ("[2001:db8::1]", "https"),
        ("[fd42::1]", "http"),
        ("localhost0", "https"),
        ("localhost.example", "https"),
    ] {
        assert_eq!(
            normalize_gateway_origin(&format!("{host}:4200")).unwrap(),
            format!("{scheme}://{host}:4200")
        );
    }
    assert_eq!(
        normalize_gateway_origin("HTTPS://LOCALHOST:4200/").unwrap(),
        "HTTPS://127.0.0.1:4200"
    );
    assert!(normalize_gateway_origin("http://[2001:db8::1]").is_err());
}

pub(crate) fn normalize_loopback_origin(raw: &str) -> Result<String, ModelError> {
    let candidate = normalize_gateway_origin(raw)
        .map_err(|_| ModelError::Invalid("external origin must be an IP loopback origin"))?;
    if candidate
        .split_once("://")
        .is_none_or(|(_, tail)| tail.contains('/'))
    {
        return Err(ModelError::Invalid(
            "external origin must be an IP loopback origin",
        ));
    }
    GatewayClientConfig::new_loopback(&candidate)
        .map_err(|_| ModelError::Invalid("external origin must be an IP loopback origin"))?;
    Ok(candidate)
}

#[test]
fn gateway_shorthand_keeps_clean_prefixes_but_local_bindings_require_root() {
    for (input, expected) in [
        ("4200/v1", "http://127.0.0.1:4200"),
        ("localhost:11434/v1", "http://127.0.0.1:11434"),
        ("api.newapi.pro/v1", "https://api.newapi.pro"),
        (
            "https://gateway.example.com/newapi/v1/",
            "https://gateway.example.com/newapi",
        ),
        ("127.0.0.1:4200/a/b/", "http://127.0.0.1:4200/a/b"),
    ] {
        assert_eq!(normalize_gateway_origin(input).unwrap(), expected);
    }
    for path in [
        "//", "/v1//", "/a/..", "/a?query", "/a#hash", "/%2E", "/a%5cb", "/a%2Fb",
    ] {
        assert!(normalize_gateway_origin(&format!("localhost:4200{path}")).is_err());
    }
    assert_eq!(
        normalize_loopback_origin("localhost:4200/v1/").unwrap(),
        "http://127.0.0.1:4200"
    );
    for input in [
        "127.0.0.1:4200/newapi/v1",
        "127.0.0.1:4200//",
        "192.168.1.1/v1",
    ] {
        assert!(normalize_loopback_origin(input).is_err());
    }
}
