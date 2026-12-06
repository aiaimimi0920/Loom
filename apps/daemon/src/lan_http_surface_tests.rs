//! Independent LAN boundary oracle built from raw HTTP requests; real Device, attachment, and lifecycle flows are verified separately by dual-native joint tests.
use super::*;
const DEVICE: &str =
    "Authorization: Device fixture-session\r\nX-Loom-Device-Nonce: unique-surface\r\n";
fn parse(method: &str, path: &str, extra: &str) -> Result<Request> {
    parse_with_host(method, path, "127.0.0.1:8766", extra)
}

fn parse_with_host(method: &str, path: &str, host: &str, extra: &str) -> Result<Request> {
    let bytes = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n");
    read_request(&mut bytes.as_bytes(), "127.0.0.1:8766")
}
#[test]
fn surface_lan_routes_allow_only_attach_lifecycle_and_device_stream() {
    for path in [
        "/v1/surfaces/attach",
        "/v1/surfaces/instances/surface:fixture/lifecycle",
    ] {
        assert!(parse(
            "POST",
            path,
            &format!("{DEVICE}Content-Type: application/json\r\n")
        )
        .is_ok());
        assert!(parse("GET", path, DEVICE).is_err());
        assert!(parse("POST", &(path.to_owned() + "?admin=1"), DEVICE).is_err());
        assert_eq!(body_limit(path), 16 * 1024);
    }
    for path in [
        "/v1/surfaces/stream",
        "/v1/surfaces/stream?after=0&timeoutMs=0",
        "/v1/surfaces/stream?timeoutMs=5000&after=17",
    ] {
        assert!(parse("GET", path, DEVICE).is_ok(), "{path}");
    }
    for path in [
        "/v1/surfaces",
        "/v1/surfaces/instances",
        "/v1/surfaces/instances/surface:x",
        "/v1/surfaces/instances/surface:x/mount",
        "/v1/surfaces/instances/surface:x/attachments",
        "/v1/surfaces/instances/surface:x/events",
        "/v1/surfaces/actions/cancel",
        "/v1/surfaces/resources/digest?leaseId=x",
        "/v1/surfaces/stream?deviceId=other",
        "/v1/surfaces/stream?after=1&after=2",
        "/v1/surfaces/stream?%61fter=1",
        "/v1/surfaces/stream?after=-1",
        "/v1/surfaces/stream?after=18446744073709551616",
        "/v1/surfaces/stream?timeoutMs=5001",
        "/v1/surfaces/stream?after=%30",
        "/v1/surfaces/stream?",
        "/v1/surfaces/stream?after=0&",
    ] {
        assert!(parse("GET", path, DEVICE).is_err(), "{path}");
        assert!(
            parse(
                "POST",
                path,
                &format!("{DEVICE}Content-Type: application/json\r\n")
            )
            .is_err(),
            "{path}"
        );
    }
    for id in [
        "",
        ".",
        "..",
        "%2e%2e",
        "surface:x/part",
        "surface:x%2Fpart",
        "surface:x\\part",
        "surface:x#bad",
    ] {
        assert!(parse(
            "POST",
            &format!("/v1/surfaces/instances/{id}/lifecycle"),
            &format!("{DEVICE}Content-Type: application/json\r\n")
        )
        .is_err());
    }
}
#[test]
fn surface_lan_requires_device_nonce_no_browser_and_original_bounds() {
    let path = "/v1/surfaces/attach";
    for auth in [
        "",
        "Authorization: Device \r\n",
        "Authorization: Bearer admin\r\n",
        "Authorization: Device fixture\r\n",
        "X-Loom-Device-Nonce: unique\r\n",
    ] {
        assert!(parse(
            "POST",
            path,
            &format!("{auth}Content-Type: application/json\r\n")
        )
        .is_err());
    }
    for (extra, expected) in [
        ("Cookie: private=1\r\n", "Unsupported LAN header"),
        (
            "Origin: https://127.0.0.1:8766\r\n",
            "Unsupported LAN header",
        ),
        ("Upgrade: websocket\r\n", "Upgrade not available over LAN"),
        ("Transfer-Encoding: chunked\r\n", "Unsupported LAN header"),
        ("Expect: 100-continue\r\n", "Unsupported LAN header"),
        ("Host: 127.0.0.1:8766\r\n", "Duplicate header"),
        (
            "Content-Length: 16385\r\n",
            "LAN request body exceeds limit",
        ),
    ] {
        let result = parse(
            "POST",
            path,
            &format!("{DEVICE}Content-Type: application/json\r\n{extra}"),
        );
        assert_eq!(
            result.err().expect("reject LAN request").to_string(),
            expected
        );
    }
    let wrong_host = parse_with_host(
        "POST",
        path,
        "localhost:8766",
        &format!("{DEVICE}Content-Type: application/json\r\n"),
    );
    assert_eq!(
        wrong_host.err().expect("reject wrong Host").to_string(),
        "Unexpected LAN Host"
    );
    let get_body = parse(
        "GET",
        "/v1/surfaces/stream",
        &format!("{DEVICE}Content-Length: 1\r\n"),
    );
    assert_eq!(
        get_body.err().expect("reject GET body").to_string(),
        "LAN GET body is not allowed"
    );
}
