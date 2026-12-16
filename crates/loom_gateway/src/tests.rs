use super::*;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

fn request(model: &str) -> GatewayChatRequest {
    GatewayChatRequest {
        model: model.to_owned(),
        messages: vec![
            GatewayChatMessage::system("return JSON"),
            GatewayChatMessage::user("hello"),
        ],
        stream: false,
        temperature: None,
        response_format: None,
    }
}

pub(super) fn read_request(socket: &mut std::net::TcpStream) -> String {
    let (headers, body) = read_binary_request(socket);
    headers + std::str::from_utf8(&body).expect("request is UTF-8")
}

pub(super) fn read_binary_request(socket: &mut std::net::TcpStream) -> (String, Vec<u8>) {
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("set mock read timeout");
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 1024];
    let header_end;
    loop {
        let bytes = socket.read(&mut chunk).expect("read request");
        assert!(bytes > 0, "mock request ended before headers");
        buffer.extend_from_slice(&chunk[..bytes]);
        if let Some(index) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            header_end = index + 4;
            break;
        }
    }
    let headers = String::from_utf8_lossy(&buffer[..header_end]);
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().expect("content length"))
        })
        .unwrap_or(0);
    while buffer.len() < header_end + content_length {
        let bytes = socket.read(&mut chunk).expect("read request body");
        assert!(bytes > 0, "mock request ended before body");
        buffer.extend_from_slice(&chunk[..bytes]);
    }
    let body = buffer.split_off(header_end);
    assert_eq!(body.len(), content_length);
    (String::from_utf8(buffer).unwrap(), body)
}

pub(super) fn write_response(mut socket: std::net::TcpStream, status: &str, body: &str) {
    socket
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-Request-Id: request-test\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .expect("write mock response");
}

#[test]
fn gateway_client_posts_openai_chat_request_with_auth_header() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock gateway");
    let address = listener.local_addr().expect("mock address");
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept request");
        let request = read_request(&mut socket);
        let request_lower = request.to_ascii_lowercase();
        assert!(request.starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(request_lower.contains("authorization: bearer test-token"));
        let body = r#"{
            "id":"chatcmpl-test",
            "model":"gpt-test-resolved",
            "choices":[{"index":0,"message":{"role":"assistant","content":"hello from gateway"},"finish_reason":"stop"}]
        }"#;
        write_response(socket, "200 OK", body);
    });

    let client = GatewayClient::new(
        GatewayClientConfig::new(format!("http://{address}")).with_auth_token("test-token"),
    )
    .expect("create client");
    assert_eq!(client.origin_kind(), GatewayOriginKind::Loopback);
    let response = client.chat(request("gpt-test")).expect("chat response");
    assert_eq!(response.content, "hello from gateway");
    assert_eq!(response.model, "gpt-test-resolved");
    assert_eq!(response.request_id.as_deref(), Some("request-test"));
    server.join().expect("mock server");
}

#[test]
fn gateway_classifies_loopback_private_lan_and_remote_tls_origins() {
    assert_eq!(
        classify_gateway_origin("http://127.0.0.1:4200").expect("loopback"),
        GatewayOriginKind::Loopback
    );
    assert_eq!(
        classify_gateway_origin("http://192.168.1.25:4200").expect("rfc1918 192.168"),
        GatewayOriginKind::PrivateLan
    );
    assert_eq!(
        classify_gateway_origin("http://10.0.0.8:4200").expect("rfc1918 10"),
        GatewayOriginKind::PrivateLan
    );
    assert_eq!(
        classify_gateway_origin("http://172.16.4.9:4200").expect("rfc1918 172.16"),
        GatewayOriginKind::PrivateLan
    );
    assert_eq!(
        classify_gateway_origin("http://[fd12:3456::1]:4200").expect("ipv6 ula"),
        GatewayOriginKind::PrivateLan
    );
    assert_eq!(
        classify_gateway_origin("https://gateway.example.com").expect("remote https"),
        GatewayOriginKind::RemoteTls
    );
}

#[test]
fn gateway_base_paths_are_validated_before_url_normalization() {
    for (suffix, prefix) in [
        ("", ""),
        ("/", ""),
        ("/v1", ""),
        ("/v1/", ""),
        ("/newapi", "/newapi"),
        ("/newapi/v1/", "/newapi"),
        ("/a/v10/v1", "/a/v10"),
        ("/a/b/", "/a/b"),
    ] {
        let base = format!("https://api.newapi.pro{suffix}");
        let client = GatewayClient::new(GatewayClientConfig::new(base).without_proxy()).unwrap();
        assert_eq!(client.models_url.path(), format!("{prefix}/v1/models"));
        assert_eq!(
            client.chat_url.path(),
            format!("{prefix}/v1/chat/completions")
        );
        assert_eq!(
            client.image_edits_url.path(),
            format!("{prefix}/v1/images/edits")
        );
    }
    for suffix in [
        "?query", "/a#hash", "//", "/a//b", "/a/.", "/../x", "/a/../v1", "/a%2fb", "/%2F",
        "/a%5Cb", "/%5c", "/%2e.", "/a%2Eb", "/a\\b", "/a@b", "/a b", "/a\tb", "/a\n",
    ] {
        assert!(
            classify_gateway_origin(&format!("https://gateway.example{suffix}")).is_err(),
            "{suffix:?}"
        );
    }
    for raw in [
        "http://example.org/v1",
        "http://8.8.8.8/v1",
        "http://localhost/v1",
        "http://127.1/v1",
        "http://2130706433/v1",
        "https:///newapi",
        "https://@gateway.example",
        "https://user:pass@gateway.example/a",
        " https://gateway.example",
        "ftp://gateway.example",
    ] {
        assert!(classify_gateway_origin(raw).is_err(), "{raw:?}");
    }
}

#[test]
fn gateway_client_lists_models_and_forwards_raw_chat_completion() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock gateway");
    let address = listener.local_addr().expect("mock address");
    let server = thread::spawn(move || {
        let (mut s1, _) = listener.accept().expect("accept models");
        let r1 = read_request(&mut s1);
        assert!(r1.starts_with("GET /newapi/v1/models HTTP/1.1"));
        write_response(
            s1,
            "200 OK",
            r#"{"object":"list","data":[{"id":"qwen-lan"}]}"#,
        );

        let (mut s2, _) = listener.accept().expect("accept chat");
        let r2 = read_request(&mut s2);
        assert!(r2.starts_with("POST /newapi/v1/chat/completions HTTP/1.1"));
        assert!(r2.contains("\"stream\":false"));
        write_response(
            s2,
            "200 OK",
            r#"{"id":"cmpl-1","model":"qwen-lan","choices":[{"message":{"role":"assistant","content":"ok"}}]}"#,
        );
    });

    let client = GatewayClient::new(GatewayClientConfig::new(format!(
        "http://{address}/newapi/v1"
    )))
    .expect("client");
    let models = client.list_models().expect("list models");
    assert_eq!(models["data"][0]["id"], "qwen-lan");

    let (completion, req_id) = client
        .chat_completion(&json!({
            "model": "qwen-lan",
            "messages": [{"role": "user", "content": "ping"}],
            "stream": true
        }))
        .expect("chat completion");
    assert_eq!(completion["choices"][0]["message"]["content"], "ok");
    assert_eq!(req_id.as_deref(), Some("request-test"));
    server.join().expect("mock server");
}

#[test]
fn loopback_config_requires_a_bare_http_origin_with_loopback_ip() {
    assert!(GatewayClientConfig::new_loopback("http://127.0.0.1:4200").is_ok());
    assert!(GatewayClientConfig::new_loopback("http://[::1]:4200").is_ok());
    assert!(GatewayClientConfig::new_loopback("http://127.0.0.1:4200/v1/").is_ok());
    assert!(GatewayClientConfig::new_loopback("https://127.1:4200").is_err());
    assert!(GatewayClientConfig::new_loopback("http://10.0.0.2:4200").is_err());
    assert!(GatewayClientConfig::new_loopback("https://10.0.0.2:4200").is_err());
    assert!(GatewayClientConfig::new_loopback("http://127.0.0.1:4200/api").is_err());
    assert!(GatewayClientConfig::new_loopback("http://user:pass@127.0.0.1:4200").is_err());
    assert!(GatewayClientConfig::new_loopback("ftp://127.0.0.1:4200").is_err());
}
