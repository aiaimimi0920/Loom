fn inline_preview_document(url: Arc<str>) -> Arc<otter_canvas::OtterCanvasDocument> {
    let (mut doc, _) = active_canvas_fixture(1, 4);
    Arc::make_mut(&mut doc).override_preview_source(
        "pin-0",
        otter_canvas::OtterCanvasPreviewSource::DataUrl(url),
        Some("same-token"),
    );
    doc
}

fn inline_preview_request(doc: &Arc<otter_canvas::OtterCanvasDocument>) -> RouteResponse {
    otter_canvas_preview_from_document_result("pin-0", Ok(doc.clone())).unwrap()
}

fn inline_preview_wire(response: &RouteResponse, output: &mut Vec<u8>) {
    match response {
        RouteResponse::Binary {
            status,
            content_type,
            body,
        } => {
            write_binary_response(output, *status, content_type, body).unwrap();
        }
        RouteResponse::SharedBinary {
            status,
            content_type,
            body,
        } => {
            write_binary_response(output, *status, content_type, body).unwrap();
        }
        _ => panic!("expected preview bytes"),
    }
}

#[test]
fn inline_preview_bytes_follow_the_resolved_source_not_the_node_token() {
    let original = inline_preview_document(test_png_base64().into());
    let jpeg = [0xff, 0xd8, 0xff, 0x01];
    let replaced =
        inline_preview_document(format!("data:image/png;base64,{}", BASE64.encode(jpeg)).into());
    assert_eq!(
        original.snapshot.nodes[0].preview_url,
        replaced.snapshot.nodes[0].preview_url
    );
    for (doc, mime, bytes) in [
        (&original, "image/png", test_png_bytes()),
        (&replaced, "image/jpeg", jpeg.to_vec()),
    ] {
        let mut expected = Vec::new();
        write_binary_response(&mut expected, 200, mime, &bytes).unwrap();
        for _ in 0..2 {
            let mut actual = Vec::new();
            inline_preview_wire(&inline_preview_request(doc), &mut actual);
            assert_eq!(actual, expected);
        }
    }
    for bad in ["data:image/png;base64,!!!!", "data:image/png;base64,YWJj"] {
        let invalid = inline_preview_document(bad.into());
        let body = expect_text_route_response(inline_preview_request(&invalid), 415);
        assert!(body.contains("unsupported_preview_type"));
    }
    let missing = otter_canvas_preview_from_document_result("removed", Ok(original)).unwrap();
    expect_text_route_response(missing, 404);
}

#[test]
#[ignore = "manual inline preview benchmark; resolved document and memory writer, no socket"]
fn inline_preview_request_cost() {
    for size in [128, 512] {
        let mut seed = 1u32;
        let pixels: Vec<_> = (0..size * size * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect();
        let url = encode_otter_live_preview(size, size, &pixels).unwrap();
        let doc = inline_preview_document(url);
        let mut output = Vec::new();
        inline_preview_wire(&inline_preview_request(&doc), &mut output);
        let mut prepare = Vec::new();
        let mut writes = Vec::new();
        for _ in 0..51 {
            output.clear();
            let start = Instant::now();
            let response = inline_preview_request(&doc);
            prepare.push(start.elapsed());
            let start = Instant::now();
            inline_preview_wire(&response, &mut output);
            writes.push(start.elapsed());
            std::hint::black_box(&output);
        }
        prepare.sort_unstable();
        writes.sort_unstable();
        eprintln!(
            "size={size} wire_bytes={} prepare={:?} write={:?}",
            output.len(),
            prepare[25],
            writes[25]
        );
    }
}
