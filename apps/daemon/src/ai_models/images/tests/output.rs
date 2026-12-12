//! Image result envelopes are replayed byte-for-byte, including PNG padding and field order.
use super::*;
use loom_gateway::{GatewayImageOutput, GatewayImageResponse, GatewayImageRole};

fn response(planes: Vec<Vec<u8>>) -> GatewayImageResponse {
    let single = planes.len() == 1;
    GatewayImageResponse {
        model: "fixture-中文".into(),
        request_id: None,
        images: planes
            .into_iter()
            .enumerate()
            .map(|(i, png)| GatewayImageOutput {
                png,
                width: 2048,
                height: 1536,
                role: if single {
                    GatewayImageRole::Edited
                } else if i == 0 {
                    GatewayImageRole::Background
                } else {
                    GatewayImageRole::Foreground
                },
                order: i as u32,
            })
            .collect(),
    }
}

#[test]
fn result_envelope_preserves_base64_boundaries_hashes_and_layer_order() {
    for count in [1, 6] {
        // The wire encoder consumes already verified bytes, not a PNG decoder.
        let planes: Vec<Vec<u8>> = (0..count)
            .map(|i| (0..1023 + i).map(|j| (j + i) as u8).collect())
            .collect();
        let expected = response(planes.clone()).images.into_iter().map(|item| format!(
            r#"{{"png":"{}","width":2048,"height":1536,"role":{},"order":{},"sha256":"{}","x":0,"y":0}}"#,
            STANDARD.encode(&item.png), serde_json::to_string(&item.role).unwrap(),
            item.order, crate::sha256_bytes(&item.png)
        )).collect::<Vec<_>>().join(",");
        let kind = if count == 1 { "single" } else { "layers" };
        let actual = wire::success("test-id", response(planes)).unwrap();
        assert_eq!(
            actual,
            format!(
                r#"{{"version":1,"requestId":"test-id","state":"succeeded","result":{{"model":"fixture-中文","kind":"{kind}","images":[{expected}]}}}}"#
            )
        );
    }
}

#[test]
fn result_keeps_external_values_inside_their_json_strings() {
    let mut input = response(vec![vec![0xfb, 0xff]]);
    let id = "id\"},\"state\":\"failed\\\n";
    let model = "模型\\\"\t\u{0000}end";
    input.model = model.into();
    let body = wire::success(id, input).unwrap();
    let actual: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(actual["requestId"], id);
    assert_eq!(actual["state"], "succeeded");
    assert_eq!(actual["result"]["model"], model);
    assert_eq!(actual["result"]["images"][0]["png"], "+/8=");
}

#[test]
#[ignore = "Measure one bounded 24 MiB result in a fresh libtest process"]
fn measure_large_layer_response() {
    let input = response((0..3).map(|i| vec![0x70 + i; 8 * 1024 * 1024]).collect());
    let start = Instant::now();
    let output = wire::success("test-id", input).unwrap();
    let elapsed = start.elapsed().as_micros();
    println!(
        "image-result us={elapsed} bytes={} sha256={}",
        output.len(),
        crate::sha256_bytes(output.as_bytes())
    );
    assert!(output.len() > 32 * 1024 * 1024);
}
