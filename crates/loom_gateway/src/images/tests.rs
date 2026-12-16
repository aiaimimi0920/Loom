use std::io::Write;
use std::net::TcpListener;
use std::thread;

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use serde_json::json;

use super::*;
use crate::tests::{read_binary_request, read_request, write_response};
use crate::GatewayClientConfig;

const TIMEOUT: Duration = Duration::from_secs(3);

fn png(pixels: &[u8]) -> Vec<u8> {
    let mut bytes = vec![];
    PngEncoder::new(&mut bytes)
        .write_image(pixels, pixels.len() as u32 / 4, 1, ExtendedColorType::Rgba8)
        .unwrap();
    bytes
}

fn sample(color: u8, alpha: u8) -> Vec<u8> {
    png(&[color, 1, 2, 255, 7, 8, 9, alpha])
}

fn request() -> GatewayImageRequest {
    GatewayImageRequest {
        model: "fixture".into(),
        background: None,
        image_size: None,
        aspect_ratio: None,
        prompt: "私密指令".into(),
        image: sample(1, 0),
        references: vec![],
        mask: None,
    }
}

fn client(listener: &TcpListener) -> GatewayClient {
    let config =
        GatewayClientConfig::new_loopback(format!("http://{}", listener.local_addr().unwrap()))
            .unwrap()
            .with_auth_token("test-only");
    GatewayClient::new(config).unwrap()
}

fn item(order: u32, data: Vec<u8>) -> Value {
    json!({"b64_json":STANDARD.encode(data),"mime_type":"image/png","order":order})
}

fn result(data: Vec<Value>) -> Value {
    json!({"model":"fixture","data":data})
}

fn parse(req: GatewayImageRequest, result: &Value) -> GatewayResult<GatewayImageResponse> {
    let (_, _, expected) = input::prepare(req)?;
    response::parse(&serde_json::to_vec(result).unwrap(), expected, None)
}

fn boundary(headers: &str) -> &str {
    let value = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-type")
                .then_some(value.trim())
        })
        .unwrap();
    let token = value
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap();
    assert!((1..=70).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric()));
    token
}

#[test]
fn guarded_submission_sends_only_selected_static_pixels_in_order_and_one_binary_mask() {
    let gateway = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = client(&gateway);
    let server = thread::spawn(move || {
        let (mut socket, _) = gateway.accept().unwrap();
        let (raw, body) = read_binary_request(&mut socket);
        assert!(raw.starts_with("POST /v1/images/edits HTTP/1.1"));
        assert!(raw
            .to_lowercase()
            .contains("authorization: bearer test-only"));
        let token = boundary(&raw);
        let mut expected = Vec::new();
        for (name, text) in [
            ("model", "fixture"),
            ("prompt", "私密指令"),
            ("response_format", "b64_json"),
            ("background", "opaque"),
            ("image_size", "2K"),
            ("aspect_ratio", "21:9"),
        ] {
            write!(
                expected,
                "--{token}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{text}\r\n"
            )
            .unwrap();
        }
        let mut file = |name: &str, filename: &str, pixels: &[u8]| {
            write!(expected, "--{token}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n").unwrap();
            expected.extend(png(pixels));
            expected.extend_from_slice(b"\r\n");
        };
        for (index, color) in [1, 42, 23].into_iter().enumerate() {
            file(
                "image",
                &format!("image-{index}.png"),
                &[color, 1, 2, 255, 0, 0, 0, 0],
            );
        }
        file("mask", "mask.png", &[0, 0, 0, 255, 0, 0, 0, 0]);
        write!(expected, "--{token}--\r\n").unwrap();
        assert_eq!(body, expected);
        let body = result(vec![item(0, sample(33, 255))]);
        write_response(socket, "200 OK", &body.to_string());
    });
    let mut req = request();
    req.background = Some("opaque".into());
    req.image_size = Some("2K".into());
    req.aspect_ratio = Some("21:9".into());
    req.references = vec![sample(42, 0), sample(23, 0)];
    req.mask = Some(sample(7, 0));
    let response = client.edit_image_guarded(req, TIMEOUT, || true).unwrap();
    assert_eq!(response.request_id.as_deref(), Some("request-test"));
    assert_eq!(response.model, "fixture");
    assert_eq!(response.images.len(), 1);
    assert!(response.images[0].opaque && !response.images[0].has_alpha);
    assert_eq!(response.images[0].png, sample(33, 255));
    server.join().unwrap();
}

#[test]
fn subpath_gpt_image_omits_response_format_and_accepts_standard_images_response() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = GatewayClient::new(GatewayClientConfig::new(format!(
        "http://{}/newapi/v1",
        listener.local_addr().unwrap()
    )))
    .unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let (headers, body) = read_binary_request(&mut socket);
        assert!(headers.starts_with("POST /newapi/v1/images/edits HTTP/1.1"));
        let token = boundary(&headers);
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"model\"\r\n\r\ngpt-image-1\r\n"));
        assert!(!text.contains("response_format"));
        assert!(text.ends_with(&format!("--{token}--\r\n")));
        let reply = json!({"created":1713833628, "background":"opaque", "size":"1024x1024",
            "data":[{"b64_json":STANDARD.encode(sample(33,255)), "revised_prompt":"ok"}]});
        write_response(socket, "200 OK", &reply.to_string());
    });
    let req = GatewayImageRequest {
        model: "gpt-image-1".into(),
        ..request()
    };
    let reply = client.edit_image(req, TIMEOUT).unwrap();
    assert_eq!(reply.model, "gpt-image-1");
    assert_eq!(reply.images[0].png, sample(33, 255));
    assert_eq!(reply.images[0].order, 0);
    server.join().unwrap();
}

#[test]
fn malformed_inputs_revocation_and_expired_budget_make_no_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = client(&listener);
    let mut invalid = vec![
        GatewayImageRequest {
            background: Some("auto".into()),
            ..request()
        },
        GatewayImageRequest {
            image_size: Some("8K".into()),
            ..request()
        },
        GatewayImageRequest {
            aspect_ratio: Some("2:1".into()),
            ..request()
        },
    ];
    for mask in [sample(5, 23), sample(8, 255), png(&[0; 4])] {
        let mut req = request();
        req.mask = Some(mask);
        invalid.push(req);
    }
    let mut req = request();
    req.image.truncate(req.image.len() - 3);
    invalid.push(req);
    let mut req = request();
    req.image = png(&vec![255; 4097 * 4]);
    invalid.push(req);
    let mut req = request();
    req.references = vec![sample(1, 0); MAX_REFERENCES + 1];
    invalid.push(req);
    let mut req = request();
    req.prompt = "x".repeat(4097);
    invalid.push(req);
    for req in invalid {
        assert!(matches!(
            client.edit_image(req, TIMEOUT),
            Err(GatewayError::InvalidImageRequest(_))
        ));
    }
    assert!(matches!(
        client.edit_image_guarded(request(), TIMEOUT, || false),
        Err(GatewayError::InvalidImageRequest(
            "image authorization changed"
        ))
    ));
    assert!(client.list_models_with_timeout(Duration::ZERO).is_err());
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn redirects_are_not_replayed_error_text_is_private_and_oversize_fails_before_download() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let destination = target.local_addr().unwrap();
    let gateway = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = client(&gateway);
    let server = thread::spawn(move || {
        for status in [307, 403, 200] {
            let (mut socket, _) = gateway.accept().unwrap();
            read_binary_request(&mut socket);
            let length = if status == 200 { MAX_WIRE_BYTES + 1 } else { 6 };
            write!(socket, "HTTP/1.1 {status} Result\r\nLocation: http://{destination}/leak\r\nContent-Length: {length}\r\nConnection: close\r\n\r\nsecret").unwrap();
        }
    });
    for code in [307, 403] {
        let error = client.edit_image(request(), TIMEOUT).err().unwrap();
        assert!(!error.to_string().contains("secret"));
        assert!(matches!(error, GatewayError::HttpStatus { status, .. } if status == code));
    }
    assert!(matches!(
        client.edit_image(request(), TIMEOUT),
        Err(GatewayError::ResponseTooLarge(_))
    ));
    server.join().unwrap();
    target.set_nonblocking(true).unwrap();
    assert_eq!(
        target.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn only_ordered_nonempty_distinct_images_are_returned() {
    let body = result(vec![
        item(0, sample(10, 255)),
        item(1, sample(11, 0)),
        item(2, sample(12, 0)),
    ]);
    let group = parse(request(), &body).unwrap();
    assert!(group.images[1].has_alpha && !group.images[1].opaque);
    assert_eq!(group.images.len(), 3);
    for (index, layer) in group.images.iter().enumerate() {
        assert_eq!(layer.order as usize, index);
        assert_eq!((layer.width, layer.height), (2, 1));
    }
    for (pointer, value) in [
        ("/model", json!(" ")),
        ("/model", json!("invalid\nid")),
        ("/model", json!("a".repeat(257))),
        ("/data/1/order", json!(2)),
        ("/data/2/mime_type", json!("image/gif")),
        ("/data/1/b64_json", json!(STANDARD.encode(png(&[0; 8])))),
        ("/data/2/b64_json", json!(STANDARD.encode(sample(11, 0)))),
        ("/data/2/b64_json", json!(STANDARD.encode(sample(1, 0)))),
        ("/data/2/b64_json", json!("not PNG")),
        ("/data/1", json!({"url":"https://example.invalid/"})),
        ("/data/1", json!({"b64_json":STANDARD.encode(b"GIF89a")})),
    ] {
        let mut invalid = body.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        assert!(
            matches!(
                parse(request(), &invalid),
                Err(GatewayError::MalformedResponse(_))
            ),
            "{pointer}"
        );
    }
    assert!(parse(request(), &result(vec![])).is_err());
    assert!(parse(
        request(),
        &result((0..7).map(|n| item(n, sample(n as u8 + 10, 255))).collect())
    )
    .is_err());
    let mut mapped = body;
    mapped["model"] = json!("gpt-image-1-2025-04-15");
    mapped["data"][0]["url"] = json!("https://example.invalid/");
    mapped["data"][1] = json!({"b64_json":STANDARD.encode(sample(11,0)), "extra":true});
    let reply = parse(request(), &mapped).unwrap();
    assert_eq!(reply.model, "fixture");
    assert_eq!(reply.images[1].order, 1);
}

#[test]
fn standard_response_keeps_png_validation_and_accepts_json_escaped_base64() {
    let png = sample(70, 255);
    let body = json!({"data":[{"b64_json":STANDARD.encode(&png)}]});
    let escaped = body
        .to_string()
        .replace("iVBOR", r"\u0069VBOR")
        .replace('/', r"\/");
    let (_, _, expected) = input::prepare(request()).unwrap();
    let reply = response::parse(escaped.as_bytes(), expected, None).unwrap();
    assert_eq!(reply.images[0].png, png);
    let mut invalid = png;
    invalid.push(0);
    for mime in [
        None,
        Some("image/png"),
        Some("image/jpeg"),
        Some("image/webp"),
    ] {
        let body = json!({"data":[{"b64_json":STANDARD.encode(&invalid), "mime_type":mime}]});
        assert!(parse(request(), &body).is_err());
    }
}

#[test]
fn transparent_results_and_optional_metadata() {
    let transparent = || GatewayImageRequest {
        background: Some("transparent".into()),
        ..request()
    };
    let mut body = result(vec![item(0, sample(42, 0)), item(1, sample(43, 0))]);
    body["created"] = json!(123);
    body["usage"] = json!({});
    body["data"][1]["revised_prompt"] = json!("new");
    assert!(parse(transparent(), &body).is_ok());
    body["data"][1] = item(1, sample(43, 255));
    assert!(parse(transparent(), &body).is_err());
}

#[test]
fn polish_guard_and_multimodal_chat_are_bounded() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = client(&listener);
    let req = || GatewayPolishRequest {
        model: "fixture".into(),
        system_prompt: "system".into(),
        user_prompt: "user".into(),
        images: vec![sample(1, 0)],
    };
    assert!(client
        .polish_multimodal_guarded(req(), TIMEOUT, || false)
        .is_err());
    let mut bad = req();
    bad.images = vec![sample(2, 0); 7];
    assert!(client
        .polish_multimodal_guarded(bad, TIMEOUT, || true)
        .is_err());
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    listener.set_nonblocking(false).unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let raw = read_request(&mut socket);
        assert!(raw.starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(raw
            .to_ascii_lowercase()
            .contains("content-type: application/json"));
        let body: Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["stream"], false);
        assert_eq!(body["temperature"], 0.2);
        assert_eq!(body["max_tokens"], 1400);
        assert_eq!(
            body["messages"][0],
            json!({"role":"system","content":"system"})
        );
        assert_eq!(
            body["messages"][1]["content"][0],
            json!({"type":"text","text":"user"})
        );
        let url = body["messages"][1]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap();
        assert_eq!(
            url,
            format!(
                "data:image/png;base64,{}",
                STANDARD.encode(png(&[1, 1, 2, 255, 0, 0, 0, 0]))
            )
        );
        let body = json!({"choices":[{"message":{"content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]}}]});
        write_response(socket, "200 OK", &body.to_string());
        let (mut socket, _) = listener.accept().unwrap();
        read_request(&mut socket);
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: 262145\r\n\r\n").unwrap();
    });
    let reply = client
        .polish_multimodal_guarded(req(), TIMEOUT, || true)
        .unwrap();
    assert_eq!(reply.content, "ab");
    assert!(matches!(
        client.polish_multimodal_guarded(req(), TIMEOUT, || true),
        Err(GatewayError::ResponseTooLarge(262144))
    ));
    server.join().unwrap();
}

#[test]
fn inventory_does_not_infer_support_from_model_names_or_corrupt_declarations() {
    let mut models = json!({"data":[{"id":"fixture"}]});
    let caps = |v: &Value| GatewayImageCapabilities::from_models(v, "fixture");
    assert!(caps(&models).is_none());
    models["data"][0]["image_edit_v1"] = json!({"max_references":8});
    let declared = caps(&models).unwrap();
    assert_eq!(declared.max_references, MAX_REFERENCES);
    models["data"][0]["image_edit_v1"] = json!(null);
    assert_eq!(caps(&models).unwrap().max_references, 0);
}

#[test]
fn normalization_discards_exif_and_charges_the_total_upload_not_just_each_image() {
    let mut container = Vec::new();
    let mut encoder = PngEncoder::new(&mut container);
    encoder
        .set_exif_metadata(b"private-preview".to_vec())
        .unwrap();
    encoder
        .write_image(&[3, 4, 5, 255], 1, 1, ExtendedColorType::Rgba8)
        .unwrap();
    assert!(container
        .windows(15)
        .any(|chunk| chunk == b"private-preview"));
    let mut budget = super::png::Budget::new(container.len() * 2 - 1);
    let raster = budget.normalize(&container, false).unwrap();
    assert_eq!(raster.png, png(&[3, 4, 5, 255]));
    assert!(budget.normalize(&container, false).is_err());
}
