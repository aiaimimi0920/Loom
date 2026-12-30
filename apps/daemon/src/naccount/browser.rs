//! The browser never receives a token; the final location contains only the outcome.
use crate::{request_security_error, ParsedHttpRequest, RouteResponse};
use std::path::Path;

pub(crate) fn callback_response(root: &Path, request: &ParsedHttpRequest) -> RouteResponse {
    let expected_origin = super::expected_callback_origin();
    let expected_host = expected_origin
        .strip_prefix("http://")
        .unwrap_or("127.0.0.1:8765");
    if request.header("host") != Some(expected_host) {
        let (status, body) = request_security_error(
            400,
            "naccount_callback_invalid",
            "Unexpected callback authority",
        );
        return RouteResponse::Text { status, body };
    }
    let message = match request.path.as_str() {
        "/v1/naccount/callback?result=success" => Some("Signed in. You may return to Loom."),
        "/v1/naccount/callback?result=failed" => {
            Some("Sign-in failed or was cancelled. Return to Loom and try again.")
        }
        _ => None,
    };
    if let Some(message) = message {
        return RouteResponse::TextWithHeaders {
            status: 200,
            headers: vec![("Cache-Control".into(), "no-store".into())],
            body: serde_json::json!({"message":message}).to_string(),
        };
    }
    let result = super::callback(root, &request.path);
    if request.header("sec-fetch-mode") == Some("navigate") {
        let outcome = if result.is_ok() { "success" } else { "failed" };
        return RouteResponse::TextWithHeaders {
            status: 303,
            headers: vec![
                (
                    "Location".into(),
                    format!("/v1/naccount/callback?result={outcome}"),
                ),
                ("Referrer-Policy".into(), "no-referrer".into()),
                ("Cache-Control".into(), "no-store".into()),
            ],
            body: String::new(),
        };
    }
    let (status, body) = match result {
        Ok(value) => (200, value.to_string()),
        Err(e) => request_security_error(e.status, e.code, e.code),
    };
    RouteResponse::Text { status, body }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn naccount_browser_finishes_on_a_clean_url_without_echoing_callback_values() {
        let root = tempfile::tempdir().unwrap();
        let mut request = ParsedHttpRequest {
            method: "GET".into(),
            path: "/v1/naccount/callback?state=test-state&error=denied".into(),
            headers: vec![
                ("host".into(), "127.0.0.1:8765".into()),
                ("sec-fetch-mode".into(), "navigate".into()),
            ],
            body: String::new(),
        };
        let RouteResponse::TextWithHeaders {
            status,
            headers,
            body,
        } = callback_response(root.path(), &request)
        else {
            panic!("expected redirect")
        };
        assert_eq!(status, 303);
        assert!(body.is_empty());
        assert!(headers.contains(&("Referrer-Policy".into(), "no-referrer".into())));
        let (_, clean) = headers.iter().find(|(k, _)| k == "Location").unwrap();
        assert_eq!(clean, "/v1/naccount/callback?result=failed");
        request.path = clean.clone();
        assert!(matches!(
            callback_response(root.path(), &request),
            RouteResponse::TextWithHeaders { status: 200, .. }
        ));
    }
}
