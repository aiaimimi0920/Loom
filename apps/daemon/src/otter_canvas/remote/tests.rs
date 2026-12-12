use super::*;
use serde_json::json;
use std::sync::atomic::Ordering;

#[test]
fn remote_canvas_readers_share_one_normalization_and_isolate_targets() {
    let dir = tempfile::tempdir().unwrap();
    let root = json!({
        "stickers": [{
            "id": "photo", "type": "sticker", "x": 1, "y": 2, "w": 80, "h": 40,
            "src": format!("data:image/png;base64,{}", "AAAA".repeat(65536))
        }],
        "links": []
    });
    let body = root.to_string();
    let snapshot = RemoteCanvasSnapshot::new(dir.path(), "a", &body, &root, 10);
    let target = "device:a";
    let documents = std::thread::scope(|scope| {
        let readers = (0..4)
            .map(|_| scope.spawn(|| snapshot.document(target).unwrap()))
            .collect::<Vec<_>>();
        readers
            .into_iter()
            .map(|reader| reader.join().unwrap())
            .collect::<Vec<_>>()
    });
    let first = &documents[0];
    let baseline = OtterCanvasDocument::from_serialized_root(
        &snapshot.path,
        body.into_bytes(),
        root,
        Some("10".to_owned()),
    )
    .with_target_preview_urls(Some(target));
    assert_eq!(first.snapshot, baseline.snapshot);
    assert_eq!(
        first.preview_source("photo"),
        baseline.preview_source("photo")
    );
    assert!(documents.iter().all(|other| Arc::ptr_eq(first, other)));
    for _ in 0..96 {
        assert!(Arc::ptr_eq(first, &snapshot.document(target).unwrap()));
    }
    assert_eq!(snapshot.normalizations.load(Ordering::Relaxed), 1);
    let old = Arc::downgrade(first);
    let wall = snapshot.document("wall:studio").unwrap();
    assert_ne!(wall.snapshot.revision, first.snapshot.revision);
    assert!(wall.snapshot.nodes[0]
        .preview_url
        .as_deref()
        .unwrap()
        .contains("target=wall%3Astudio"));
    assert!(first.snapshot.nodes[0]
        .preview_url
        .as_deref()
        .unwrap()
        .contains("target=device%3Aa"));
    for _ in 0..10 {
        assert!(Arc::ptr_eq(first, &snapshot.document(target).unwrap()));
        assert!(Arc::ptr_eq(
            &wall,
            &snapshot.document("wall:studio").unwrap()
        ));
    }
    assert_eq!(snapshot.normalizations.load(Ordering::Relaxed), 2);
    drop(documents);
    snapshot.document("wall:other").unwrap();
    assert!(old.upgrade().is_none());
    assert!(Arc::ptr_eq(
        &wall,
        &snapshot.document("wall:studio").unwrap()
    ));
}

#[test]
#[ignore = "paired direct-device snapshot read, no transport"]
fn measure_remote_canvas_reuse() {
    use std::time::Instant;
    let dir = tempfile::tempdir().unwrap();
    let root = json!({"stickers":[{
        "id":"a", "type":"sticker", "w":40, "h":20,
        "src":format!("data:image/png;base64,{}", "AAAA".repeat(65536))
    }], "links":[]});
    let body = root.to_string();
    let target = "device:a";
    let mut us = [Vec::new(), Vec::new()];
    for mode in [0, 1, 1, 0, 0, 1] {
        let snapshot = RemoteCanvasSnapshot::new(dir.path(), "a", &body, &root, 10);
        let start = Instant::now();
        for _ in 0..100 {
            let doc = if mode == 0 {
                // Old read path: clone the byte array and tree, then derive the document.
                Arc::new(
                    OtterCanvasDocument::from_serialized_root(
                        &snapshot.path,
                        body.as_bytes().to_vec(),
                        root.clone(),
                        Some("10".to_owned()),
                    )
                    .with_target_preview_urls(Some(target)),
                )
            } else {
                snapshot.document(target).unwrap()
            };
            assert!(doc.preview_source("a").is_some());
        }
        us[mode].push(start.elapsed().as_micros());
        assert_eq!(snapshot.normalizations.load(Ordering::Relaxed), mode);
    }
    eprintln!(
        "remote canvas reads=100 bytes={} rebuild_us={:?} reuse_us={:?}",
        body.len(),
        us[0],
        us[1]
    );
}

#[test]
fn remote_canvas_source_counts_follow_accepted_ids_without_building_a_document() {
    let dir = tempfile::tempdir().unwrap();
    for (name, root, count) in [
        (
            "duplicates",
            json!({"stickers":[{"id":" a "},{"id":"a"},{"id":3},{"id":" "}],"links":[]}),
            1,
        ),
        (
            "workflow",
            json!({"nodes":[{"id":"a"},{"id":"b"}],"edges":[]}),
            2,
        ),
        (
            "ambiguous",
            json!({"stickers":[{"id":"a"}],"links":[],"nodes":[],"edges":[]}),
            0,
        ),
    ] {
        let snapshot = RemoteCanvasSnapshot::new(dir.path(), "a", &root.to_string(), &root, 10);
        assert_eq!(snapshot.node_count, count, "{name}");
        assert_eq!(snapshot.normalizations.load(Ordering::Relaxed), 0);
        let document = snapshot.document("device:a").unwrap();
        assert_eq!(document.snapshot.nodes.len(), count, "{name}");
    }
}

#[test]
fn remote_canvas_file_candidates_track_missing_and_changed_images() {
    let dir = tempfile::tempdir().unwrap();
    let image_dir = dir.path().join("otter-sync/images");
    std::fs::create_dir_all(&image_dir).unwrap();
    let root = json!({
        "stickers": [{"id":"a", "previewSrc":"images/a.png", "src":"data:image/png;base64,AAAA"}],
        "links": []
    });
    let snapshot = RemoteCanvasSnapshot::new(dir.path(), "a", &root.to_string(), &root, 10);
    let first = snapshot.document("device:a").unwrap();
    assert!(first.preview_path("a").is_none());
    let image = image_dir.join("a.png");
    std::fs::write(&image, b"first").unwrap();
    let second = snapshot.document("device:a").unwrap();
    assert_eq!(
        second.preview_path("a"),
        Some(image.canonicalize().unwrap().as_path())
    );
    assert_ne!(first.snapshot.revision, second.snapshot.revision);
    std::fs::write(&image, b"replacement").unwrap();
    let third = snapshot.document("device:a").unwrap();
    assert_ne!(second.snapshot.revision, third.snapshot.revision);
    assert!(snapshot.cached.lock().unwrap().is_empty());
}
