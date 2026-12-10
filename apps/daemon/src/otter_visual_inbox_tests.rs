use super::*;
use crate::{
    mcp_share_tokens::{McpShareGrant, McpShareScope},
    ParsedHttpRequest,
};
use image::{codecs::png::PngEncoder, ColorType, ImageEncoder};
use sha2::{Digest, Sha256};
use std::sync::Barrier;

fn request(burn: bool) -> Value {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(&[5, 6, 7, 255], 1, 1, ColorType::Rgba8.into())
        .unwrap();
    json!({
        "protocol": wire::PROTOCOL, "requestId": Uuid::new_v4().hyphenated().to_string(),
        "pngSha256": format!("{:x}", Sha256::digest(&bytes)), "pngBase64": STANDARD.encode(bytes),
        "width": 1, "height": 1, "ttlSeconds": 900, "burnOnFirstRead": burn,
        "intentNote": "check layout", "ocrText": "existing text",
    })
}

#[test]
fn otter_visual_rejects_unknown_metadata_tampering_and_dimension_budget() {
    let data = request(false);
    assert!(wire::parse(&data.to_string()).is_some());
    for (key, value) in [
        ("pngSha256", json!("1".repeat(64))),
        ("width", json!(2)),
        ("height", json!(20000)),
        ("ttlSeconds", json!(901)),
        ("intentNote", json!("bad\n")),
        ("extra", json!(true)),
        ("requestId", json!("bad")),
    ] {
        let mut bad = data.clone();
        bad[key] = value;
        assert!(wire::parse(&bad.to_string()).is_none(), "{key}");
    }
    let mut wrapped = data.clone();
    let mut bytes = STANDARD
        .decode(data["pngBase64"].as_str().unwrap())
        .unwrap();
    bytes.push(23); // Legacy data after IEND is not part of the approved raster.
    wrapped["pngSha256"] = json!(format!("{:x}", Sha256::digest(&bytes)));
    wrapped["pngBase64"] = json!(STANDARD.encode(bytes));
    assert!(wire::parse(&wrapped.to_string()).is_none());
}

#[test]
fn otter_visual_concurrent_burn_has_one_owner_and_listing_does_not_consume() {
    let inbox = Inbox::default();
    let value = request(true);
    let receipt = inbox.accept(&value.to_string(), "fixture").unwrap();
    let handle = receipt["mcpHandle"].as_str().unwrap();
    let id = wire::context_id(handle).unwrap();
    assert_eq!(inbox.list().unwrap()["contexts"][0]["handle"], handle);
    let start = Barrier::new(2);
    let count = std::thread::scope(|scope| {
        let run = || {
            start.wait();
            inbox.read(id)
        };
        let workers = [scope.spawn(run), scope.spawn(run)];
        let hits = workers
            .into_iter()
            .filter_map(|w| w.join().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(hits[0]["content"][0]["data"], value["pngBase64"]);
        assert_eq!(hits[0]["content"][0]["mimeType"], "image/png");
        assert!(hits[0]["content"][1]["text"]
            .as_str()
            .unwrap()
            .contains("existing text"));
        hits.len()
    });
    assert_eq!(count, 1);
    assert_eq!(inbox.list().unwrap()["contexts"], json!([]));
}

#[test]
fn otter_visual_inbox_evicts_oldest_and_prunes_expired_without_reading() {
    let inbox = Inbox::default();
    let data = request(false).to_string();
    let first = inbox.accept(&data, "fixture").unwrap();
    for _ in 0..MAX_ENTRIES {
        inbox.accept(&data, "fixture").unwrap();
    }
    assert!(inbox.read(first["contextId"].as_str().unwrap()).is_none());
    assert_eq!(inbox.entries.lock().unwrap().queue.len(), MAX_ENTRIES);
    {
        let mut entries = inbox.entries.lock().unwrap();
        entries.queue[0].until = Instant::now();
        assert!(entries.bytes > 0);
    }
    inbox.prune();
    assert_eq!(inbox.entries.lock().unwrap().queue.len(), MAX_ENTRIES - 1);
}

#[test]
#[cfg(any(not(feature = "scoped-tests"), feature = "test-canvas"))]
fn otter_visual_http_upload_and_mcp_read_require_separate_authority() {
    let temp = tempfile::tempdir().unwrap();
    let runtime = crate::tests::test_daemon_runtime(temp.path(), None);
    let mut upload = ParsedHttpRequest {
        method: "POST".into(),
        path: wire::ROUTE.into(),
        headers: vec![("Content-Type".into(), "application/json".into())],
        body: request(false).to_string(),
    };
    assert_eq!(crate::route_with_runtime(&runtime, &upload).unwrap().0, 401);
    assert_eq!(
        runtime.otter_visual_inbox.list().unwrap()["contexts"],
        json!([])
    );
    upload.headers.push((
        "Authorization".into(),
        format!("Bearer {}", runtime.auth_token),
    ));
    let (status, receipt) = crate::route_with_runtime(&runtime, &upload).unwrap();
    assert_eq!(status, 201, "{receipt}");
    let v: Value = serde_json::from_str(&receipt).unwrap();
    let handle = &v["mcpHandle"];
    assert_eq!(v["loomId"], runtime.offline_peers.loom_id().unwrap());
    let call = |grant: &McpShareGrant, method, params: Value| -> Value {
        let (_, response) = crate::dispatch_mcp_share_jsonrpc(
            &runtime,
            grant,
            &json!({
                "jsonrpc":"2.0", "id":1, "method":method, "params":params
            })
            .to_string(),
        )
        .unwrap();
        serde_json::from_str(&response).unwrap()
    };
    let params = json!({"name":"otter_get_visual_context","arguments":{"handle":handle}});
    let mut grant = McpShareGrant {
        token_id: "fixture".into(),
        scopes: vec![McpShareScope::ScreenRead],
    };
    assert_eq!(
        call(&grant, "tools/call", params.clone())["error"]["code"],
        -32003
    );
    assert!(!call(&grant, "tools/list", json!({}))
        .to_string()
        .contains("otter_get_visual_context"));
    grant.scopes = vec![McpShareScope::OtterVisualContextRead];
    assert!(call(&grant, "tools/list", json!({}))
        .to_string()
        .contains("otter_get_visual_context"));
    assert_eq!(
        call(&grant, "tools/call", params)["result"]["content"][0]["type"],
        "image"
    );
}

#[test]
fn otter_visual_wire_rejects_whitespace_or_bidi_ocr_and_oversize_png_dimensions() {
    for bad_ocr in [" \n\t ", "ok\u{202e}spoof", "hide\u{2067}bidi"] {
        let mut req = request(false);
        req["ocrText"] = json!(bad_ocr);
        assert!(wire::parse(&req.to_string()).is_none());
    }
    let mut fake_large = request(false);
    fake_large["width"] = json!(16384);
    fake_large["height"] = json!(16384);
    assert!(wire::parse(&fake_large.to_string()).is_none());
}
