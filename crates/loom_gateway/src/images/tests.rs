use std::io::Write;
use std::net::TcpListener;
use std::thread;

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use serde_json::json;

use super::*;
use crate::tests::{read_request, write_response};
use crate::GatewayClientConfig;
use GatewayImageOperation::*;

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

fn request(operation: GatewayImageOperation) -> GatewayImageRequest {
    GatewayImageRequest {
        model: "fixture".into(),
        operation,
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

fn item(order: u32, role: &str, data: Vec<u8>) -> Value {
    json!({
        "b64_json": STANDARD.encode(data), "mime_type":"image/png",
        "role":role, "order":order, "offset_x":0, "offset_y":0
    })
}

fn result(operation: GatewayImageOperation, data: Vec<Value>) -> Value {
    json!({"model":"fixture","image_operation":operation,"data":data})
}

fn parse(operation: GatewayImageOperation, result: &Value) -> GatewayResult<GatewayImageResponse> {
    let (_, expected) = input::prepare(request(operation))?;
    response::parse(&serde_json::to_vec(result).unwrap(), expected, None)
}

fn pixels(upload: &Value) -> Vec<u8> {
    assert_eq!(upload["mime_type"], "image/png");
    let bytes = STANDARD.decode(upload["base64"].as_str().unwrap()).unwrap();
    image::load_from_memory(&bytes)
        .unwrap()
        .into_rgba8()
        .into_raw()
}

#[test]
fn guarded_submission_sends_only_selected_static_pixels_in_order_and_one_binary_mask() {
    let gateway = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = client(&gateway);
    let server = thread::spawn(move || {
        let (mut socket, _) = gateway.accept().unwrap();
        let raw = read_request(&mut socket);
        assert!(raw.starts_with("POST /v1/images/edits HTTP/1.1"));
        assert!(raw
            .to_lowercase()
            .contains("authorization: bearer test-only"));
        let body: Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["model"], "fixture");
        assert_eq!(body["prompt"], "私密指令");
        assert_eq!(body["response_format"], "b64_json");
        assert_eq!(body["image_operation"], "mask");
        let images = body["images"].as_array().unwrap();
        assert_eq!(images.len(), 3);
        for (index, color) in [1, 42, 23].into_iter().enumerate() {
            assert_eq!(pixels(&images[index]), [color, 1, 2, 255, 0, 0, 0, 0]);
        }
        assert_eq!(pixels(&body["mask"]), [0, 0, 0, 255, 0, 0, 0, 0]);
        let body = result(MaskedEdit, vec![item(0, "edited", sample(33, 255))]);
        write_response(socket, "200 OK", &body.to_string());
    });
    let mut req = request(MaskedEdit);
    req.references = vec![sample(42, 0), sample(23, 0)];
    req.mask = Some(sample(7, 0));
    let response = client.edit_image_guarded(req, TIMEOUT, || true).unwrap();
    assert_eq!(response.request_id.as_deref(), Some("request-test"));
    assert_eq!(response.model, "fixture");
    assert_eq!(response.images.len(), 1);
    assert_eq!(response.images[0].role, GatewayImageRole::Edited);
    assert_eq!(response.images[0].png, sample(33, 255));
    server.join().unwrap();
}

#[test]
fn malformed_inputs_revocation_and_expired_budget_make_no_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = client(&listener);
    let mut invalid = vec![request(MaskedEdit), request(Reference)];
    for mask in [sample(5, 23), sample(8, 255), png(&[0; 4])] {
        let mut req = request(MaskedEdit);
        req.mask = Some(mask);
        invalid.push(req);
    }
    let mut req = request(Edit);
    req.image.truncate(req.image.len() - 3);
    invalid.push(req);
    let mut req = request(Edit);
    req.image = png(&vec![255; 4097 * 4]);
    invalid.push(req);
    let mut req = request(Reference);
    req.references = vec![sample(1, 0); MAX_REFERENCES + 1];
    invalid.push(req);
    let mut req = request(Split);
    req.prompt = "x".repeat(4097);
    invalid.push(req);
    for req in invalid {
        assert!(matches!(
            client.edit_image(req, TIMEOUT),
            Err(GatewayError::InvalidImageRequest(_))
        ));
    }
    assert!(matches!(
        client.edit_image_guarded(request(Edit), TIMEOUT, || false),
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
            read_request(&mut socket);
            let length = if status == 200 { MAX_WIRE_BYTES + 1 } else { 6 };
            write!(socket, "HTTP/1.1 {status} Result\r\nLocation: http://{destination}/leak\r\nContent-Length: {length}\r\nConnection: close\r\n\r\nsecret").unwrap();
        }
    });
    for code in [307, 403] {
        let error = client.edit_image(request(Edit), TIMEOUT).err().unwrap();
        assert!(!error.to_string().contains("secret"));
        assert!(matches!(error, GatewayError::HttpStatus { status, .. } if status == code));
    }
    assert!(matches!(
        client.edit_image(request(Edit), TIMEOUT),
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
fn only_complete_positioned_nonempty_distinct_layers_are_returned() {
    let body = result(
        Split,
        vec![
            item(0, "background", sample(10, 255)),
            item(1, "foreground", sample(11, 0)),
            item(2, "foreground", sample(12, 0)),
        ],
    );
    let group = parse(Split, &body).unwrap();
    assert_eq!(group.images.len(), 3);
    for (index, layer) in group.images.iter().enumerate() {
        assert_eq!(layer.order as usize, index);
        assert_eq!((layer.width, layer.height), (2, 1));
    }
    for (pointer, value) in [
        ("/model", json!("other")),
        ("/image_operation", json!("edit")),
        ("/data/1/order", json!(2)),
        ("/data/2/offset_y", json!(1)),
        ("/data/0/role", json!("foreground")),
        ("/data/0/b64_json", json!(STANDARD.encode(sample(8, 0)))),
        ("/data/1/b64_json", json!(STANDARD.encode(sample(7, 255)))),
        ("/data/1/b64_json", json!(STANDARD.encode(png(&[0; 8])))),
        ("/data/2/b64_json", json!(STANDARD.encode(sample(11, 0)))),
        ("/data/2/b64_json", json!(STANDARD.encode(sample(1, 0)))),
        ("/data/2/b64_json", json!(STANDARD.encode(png(&[255; 4])))),
        ("/data/2/b64_json", json!("not PNG")),
        (
            "/data/1",
            json!({"b64_json": STANDARD.encode(sample(10, 0))}),
        ),
    ] {
        let mut invalid = body.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        assert!(
            matches!(
                parse(Split, &invalid),
                Err(GatewayError::MalformedResponse(_))
            ),
            "{pointer}"
        );
    }
    let mut incomplete = body.clone();
    incomplete["data"].as_array_mut().unwrap().pop();
    assert!(parse(Split, &incomplete).is_err());
    let mut ambiguous = body;
    ambiguous["data"][0]["url"] = json!("https://example.invalid/");
    assert!(parse(Split, &ambiguous).is_err());
}

#[test]
fn rejects_echo_and_candidates_but_accepts_transparent_object_and_explicit_pair() {
    let single = item(0, "object", sample(42, 0));
    assert!(parse(Extract, &result(Extract, vec![single.clone()])).is_ok());
    assert!(parse(Extract, &result(Extract, vec![single.clone(), single])).is_err());
    assert!(parse(Edit, &result(Edit, vec![item(0, "edited", sample(1, 0))])).is_err());
    let pair = result(
        ExtractAndFill,
        vec![
            item(0, "background", sample(12, 255)),
            item(1, "object", sample(42, 0)),
        ],
    );
    let pair = parse(ExtractAndFill, &pair).unwrap();
    assert_eq!(pair.images[0].role, GatewayImageRole::Background);
    assert_eq!(pair.images[1].role, GatewayImageRole::Object);
}

#[test]
fn inventory_does_not_infer_support_from_model_names_or_corrupt_declarations() {
    let mut models = json!({"data":[{"id":"fixture"}]});
    let caps = |v: &Value| GatewayImageCapabilities::from_models(v, "fixture");
    assert!(caps(&models).is_none());
    models["data"][0]["image_edit_v1"] =
        json!({"operations":["edit","reference"],"max_references":8});
    let declared = caps(&models).unwrap();
    assert_eq!(declared.operations, [Edit, Reference]);
    assert_eq!(declared.max_references, MAX_REFERENCES);
    models["data"][0]["image_edit_v1"] = json!(null);
    assert!(caps(&models).unwrap().operations.is_empty());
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
