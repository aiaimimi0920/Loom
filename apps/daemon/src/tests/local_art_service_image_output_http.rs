// Real Device, signed plugin process, and task table; uses independent PNG byte and RGBA oracles without sampling the host screen.
// Digest of the plugin fixture's original PNG, independent of either HTTP reply.
const FIXTURE_PNG_DIGEST: &str =
    "b5913ed05f14dbfb663db11a868879561e34e81c7cbd44bc05d46198e88c0b4e";

fn output_request(f: &Fixture, id: &str, input: Value) -> Value {
    json!({"protocolVersion":"loom.art.local.service.image-output.v1","call":f.service_submit(id,input,5000),"images":[]})
}
fn output_final(f: &Fixture, call: &Value) -> Value {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        let (status, response) = f.service("poll-image-output", Fixture::service_control(call));
        assert_eq!(status, 200, "{response}");
        if matches!(
            response["reply"]["status"].as_str(),
            Some("succeeded" | "failed" | "cancelled")
        ) {
            return response;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn local_art_service_image_output_http_replays_exact_png_until_cancel() {
    let f = Fixture::with_service();
    assert_eq!(f.approve(0, true).0, 200);
    let request = output_request(&f, "call:output", json!({"returnImage":true}));
    assert_eq!(f.service("submit-image-output", request.clone()).0, 200);
    let response = output_final(&f, &request["call"]);
    assert_eq!(response["reply"]["status"], "succeeded");
    assert_eq!(response["reply"]["output"], json!({"answer":42,"calls":1}));
    let parsed: loom_protocol::local_art::service::image_output::Response =
        serde_json::from_value(response.clone()).unwrap();
    let owner = serde_json::from_value(request["call"]["owner"].clone()).unwrap();
    parsed.validate(&owner).unwrap();
    let image = parsed.image.unwrap();
    let bytes = BASE64.decode(image.png).unwrap();
    assert_eq!(sha256_bytes(&bytes), FIXTURE_PNG_DIGEST);
    assert_eq!(image.digest, FIXTURE_PNG_DIGEST);
    assert_eq!((image.width, image.height), (2, 2));
    let pixels = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .unwrap()
        .to_rgba8();
    assert_eq!(pixels.dimensions(), (2, 2));
    assert_eq!(
        pixels.as_raw(),
        &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 128]
    );
    assert_eq!(
        f.service("submit-image-output", request.clone()).1,
        response
    );
    assert_eq!(f.service("submit", request["call"].clone()).0, 409);
    let control = Fixture::service_control(&request["call"]);
    assert_eq!(f.service("cancel", control.clone()).1, response["reply"]);
    assert_eq!(f.service("poll-image-output", control).0, 409);
}
#[test]
fn local_art_service_image_output_http_checks_forgery_invalid_output_cancel_and_revoked_poll() {
    let f = Fixture::with_service();
    assert_eq!(f.approve(0, true).0, 200);
    let request = output_request(&f, "call:bad-output", json!({"null":true}));
    let mut forged = request.clone();
    forged["call"]["grant"]["signature"] = json!("wrong");
    assert_eq!(f.service("submit-image-output", forged).0, 403);
    assert_eq!(f.service("submit-image-output", request.clone()).0, 200);
    let response = output_final(&f, &request["call"]);
    assert_eq!(response["reply"]["status"], "failed");
    assert!(response["image"].is_null());
    assert_eq!(response["reply"]["error"], "local_art_image_output_invalid");
    let request = output_request(
        &f,
        "call:cancel-output",
        json!({"hang":true,"returnImage":true}),
    );
    assert_eq!(f.service("submit-image-output", request.clone()).0, 200);
    f.service_started(&request["call"]);
    let control = Fixture::service_control(&request["call"]);
    assert_eq!(
        f.service("cancel", control.clone()).1["status"],
        "cancelled"
    );
    let response = output_final(&f, &request["call"]);
    assert_eq!(response["reply"]["status"], "cancelled");
    assert!(response["image"].is_null());
    assert_eq!(f.approve(1, false).0, 200);
    assert_eq!(f.service("poll-image-output", control).0, 403);
}
