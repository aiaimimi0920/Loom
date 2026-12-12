use super::*;
use crate::otter_canvas::ProjectedStickerInput;
use crate::otter_canvas_snapshot_from_result;
use serde_json::{json, Value};

fn fixture(count: usize) -> Arc<OtterCanvasDocument> {
    let inputs = (0..count)
        .map(|index| ProjectedStickerInput {
            unit_id: format!("sticker-{index}"),
            width: 320,
            height: 180,
            revision: 1,
            image_base64: "AQID".into(),
        })
        .collect::<Vec<_>>();
    Arc::new(OtterCanvasDocument::from_projected_items(
        &inputs,
        Some("42".into()),
        true,
        "device:a",
    ))
}

fn poll(token: &str) -> Poll<'_> {
    Poll::new(Path::new("profile-a"), None, token).unwrap()
}

#[test]
fn unchanged_canvas_poll_measures_same_snapshot_bytes_without_pinning_documents() {
    let stamps = Mutex::default();
    let document = fixture(128);
    let owner = document.clone();
    let (status, plain) = otter_canvas_snapshot_from_result(Ok(document.clone()), None).unwrap();
    assert_eq!(status, 200);
    assert_eq!(plain, serde_json::to_string(&document.snapshot).unwrap());
    let initial = poll("initial").respond_with(&document, &stamps).unwrap();
    let envelope: Value = serde_json::from_str(&initial).unwrap();
    assert_eq!(
        envelope["snapshot"],
        serde_json::from_str::<Value>(&plain).unwrap()
    );
    let token = envelope["canvasToken"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    let next = poll(token);
    let mut transferred = 0;
    for _ in 0..40 {
        let body = next.respond_with(&document, &stamps).unwrap();
        assert_eq!(body, r#"{"unchanged":true}"#);
        transferred += body.len();
    }
    let baseline = plain.len() * 40;
    eprintln!(
        "128 nodes, 40 unchanged polls: baseline={baseline} conditional={transferred} body bytes"
    );
    assert_eq!(transferred, 720);
    assert!(transferred * 100 < baseline);
    assert_eq!(stamps.lock().unwrap().len(), 1);
    drop(owner);
    drop(document);
    assert!(stamps.lock().unwrap()[0].document.upgrade().is_none());
}

#[test]
fn canvas_poll_rechecks_target_layout_overlay_and_control_plane_without_revision_changes() {
    let stamps = Mutex::default();
    let original = fixture(1);
    let _owner = original.clone();
    let initial = poll("initial").respond_with(&original, &stamps).unwrap();
    let initial: Value = serde_json::from_str(&initial).unwrap();
    let token = initial["canvasToken"].as_str().unwrap();
    let next = poll(token);
    // Transient targets can produce an equivalent document at a new address.
    assert_eq!(next.respond_with(&fixture(1), &stamps).unwrap(), UNCHANGED);
    let mut layout = (*original).clone();
    layout.snapshot.nodes[0].x += 1.0;
    let mut overlay = (*original).clone();
    overlay.snapshot.nodes[0].result_candidates = serde_json::from_value(json!([{
        "index": 0, "title": "updated", "imageUrl": "https://example.test/preview"
    }]))
    .unwrap();
    let different_target = Poll::new(Path::new("profile-a"), Some("wall:x"), token).unwrap();
    let different_owner = Poll::new(Path::new("profile-b"), None, token).unwrap();
    for (request, changed) in [
        (&next, Arc::new(layout)),
        (&next, Arc::new(overlay)),
        (&different_target, original.clone()),
        (&different_owner, original.clone()),
    ] {
        let body = request.respond_with(&changed, &stamps).unwrap();
        let response: Value = serde_json::from_str(&body).unwrap();
        assert_ne!(response["canvasToken"], token);
        assert_eq!(response["snapshot"], json!(changed.snapshot));
        assert_eq!(response["snapshot"]["revision"], original.snapshot.revision);
    }
}

#[test]
fn canvas_poll_rejects_bad_tokens_and_preserves_read_failures() {
    for bad in [
        "",
        "INITIAL",
        &"0".repeat(63),
        &"0".repeat(65),
        &"x".repeat(64),
    ] {
        assert!(Poll::new(Path::new("a"), None, bad).is_none());
    }
    let (status, body) = otter_canvas_snapshot_from_result(
        Err(anyhow::anyhow!("sensitive detail")),
        Some(poll(&"0".repeat(64))),
    )
    .unwrap();
    assert_eq!(status, 500);
    assert!(body.contains("hook_canvas_error"));
    assert!(!body.contains("sensitive detail"));
}
