// Focused unit tests for the restricted LAN HTTPS-to-loopback route and header boundary.
use super::*;

#[test]
fn locale_lan_adapter_only_admits_device_report() {
    assert!(allowed("POST", "/v1/otter/locale-report"));
    assert!(!allowed("GET", "/v1/otter/locale-report"));
    assert!(!allowed("POST", "/v1/devices/device-one/locale-requests"));
    assert!(!allowed("POST", "/v1/otter/locale-report/extra"));
    assert_eq!(body_limit("/v1/otter/locale-report"), 8 * 1024);
    assert!(allowed("POST", "/v1/otter/shortcut-report"));
    assert!(!allowed("GET", "/v1/otter/shortcut-report"));
    assert!(!allowed("POST", "/v1/devices/device-one/shortcut-requests"));
    assert_eq!(body_limit("/v1/otter/shortcut-report"), 16 * 1024);
    assert!(allowed("POST", "/v1/otter/pin-interaction-report"));
    assert!(!allowed("GET", "/v1/otter/pin-interaction-report"));
    assert!(!allowed("PUT", "/api/v1/otter/devices/id/pin-interaction"));
    assert_eq!(body_limit("/v1/otter/pin-interaction-report"), 8 * 1024);
    assert!(allowed("POST", "/v1/otter/watermark-report"));
    assert!(!allowed("GET", "/v1/otter/watermark-report"));
    assert!(!allowed("GET", "/v1/devices/device-one/watermark"));
    assert!(!allowed(
        "POST",
        "/v1/devices/device-one/watermark-requests"
    ));
    assert_eq!(body_limit("/v1/otter/watermark-report"), 8 * 1024);
}

#[test]
fn local_art_routes_preserve_device_only_exact_scope_and_body_limits() {
    assert!(allowed("GET", "/v1/art/local/issuer"));
    assert!(!allowed("POST", "/v1/art/local/issuer"));
    for (path, limit) in [
        ("/v1/art/local/describe", 16 * 1024),
        ("/v3/art/local/prepare-package", 16 * 1024),
        ("/v1/art/local/live-viewer/attach", 32 * 1024),
        ("/v1/art/local/live-viewer/control", 32 * 1024),
        ("/v1/art/local/live-trigger", 32 * 1024),
        ("/v1/art/local/service/submit", 96 * 1024),
        (
            "/v1/art/local/service/submit-images",
            loom_protocol::local_art::service::images::MAX_REQUEST,
        ),
        (
            "/v1/art/local/service/submit-image-output",
            loom_protocol::local_art::service::images::MAX_REQUEST,
        ),
        ("/v1/art/local/service/poll-image-output", 96 * 1024),
        ("/v1/art/local/service/poll", 96 * 1024),
        ("/v1/art/local/service/cancel", 96 * 1024),
        (
            loom_protocol::local_art::service::ACKNOWLEDGE_PATH,
            96 * 1024,
        ),
    ] {
        assert!(allowed("POST", path));
        assert!(!allowed("GET", path));
        assert!(!allowed("PUT", path));
        assert!(!allowed("POST", &format!("{path}/")));
        assert!(!allowed("POST", &format!("{path}?admin=true")));
        assert_eq!(body_limit(path), limit);
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:8766\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            limit + 1
        );
        let error = read_request(&mut head.as_bytes(), "127.0.0.1:8766")
            .err()
            .expect("reject oversized Local Art body");
        assert_eq!(
            error.to_string(),
            "LAN request body exceeds limit",
            "{path}"
        );
    }
    for path in [
        "/v1/art/local/prepare",
        "/v1/art/local/prepare-cached",
        "/v1/art/local/prepare-resumable",
        "/v1/art/local/prepare-package",
        "/v2/art/local/prepare-package",
        "/v1/art/local/approvals",
        "/v1/art/local/approvals/preview",
        "/v1/art/local/approvals/change",
        "/v1/invoke",
        "/v1/art/local/service/admin",
    ] {
        assert!(!allowed("POST", path));
        assert!(!allowed("GET", path));
    }
}

#[test]
fn shared_projection_routes_have_bounded_image_budget() {
    for route in [
        "create", "inspect", "accept", "targets", "inbox", "receipt", "edit", "update", "read",
        "unlink",
    ] {
        let path = format!("/v1/projections/{route}");
        assert!(allowed("POST", &path));
        assert!(!allowed("GET", &path));
        assert_eq!(
            body_limit(&path),
            if route == "edit" {
                256 * 1024
            } else {
                loom_protocol::projection::MAX_PROJECTION_HTTP_BYTES
            }
        );
    }
    assert!(!allowed("POST", "/v1/projections/create?admin=true"));
    assert!(!allowed("POST", "/v1/projections/configuration"));
    assert_eq!(body_limit("/v1/otter/connections/request"), MAX_BODY);
}

#[test]
fn lan_route_boundary_rejects_management_and_request_smuggling() {
    for path in [
        "/status",
        "/v1/otter/connections/policy",
        "/v1/devices",
        "/v1/otter/identity?token=x",
        "http://evil/v1/otter/identity",
    ] {
        assert!(!allowed("GET", path));
        assert!(!allowed("POST", path));
    }
    let valid = "GET /v1/otter/identity HTTP/1.1\r\nHost: 192.168.1.2:8766\r\n";
    assert!(read_request(&mut format!("{valid}\r\n").as_bytes(), "192.168.1.2:8766").is_ok());
    for extra in [
        "Authorization: Bearer admin\r\n",
        "Cookie: loom_admin=secret\r\n",
        "Origin: https://evil\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Host: other\r\n",
    ] {
        assert!(read_request(
            &mut format!("{valid}{extra}\r\n").as_bytes(),
            "192.168.1.2:8766"
        )
        .is_err());
    }
}
