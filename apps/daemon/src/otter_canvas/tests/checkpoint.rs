// Active live snapshots defer to disk only for a strictly newer valid document.
fn checkpoint_fixture(revision: u64, count: usize) -> Value {
    let preview = format!("data:image/png;base64,{}", "AQID".repeat(256));
    let nodes: Vec<_> = (0..count)
        .map(|i| {
            serde_json::json!({
                "id":format!("pin-{i}"), "type":"sticker", "src":preview,
                "x":i*160, "y":0, "w":120, "h":100
            })
        })
        .collect();
    serde_json::json!({
        "documentSchemaVersion":1, "documentRevision":revision, "stickers":nodes, "links":[]
    })
}

#[test]
fn checkpoint_tracks_both_revisions_and_same_timestamp_rewrites() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut cache = OtterCanvasDocumentCache::default();
    let live = checkpoint_fixture(7, 1);
    let live_bytes = serde_json::to_vec(&live).unwrap();
    fs::write(&path, checkpoint_fixture(6, 1).to_string()).unwrap();
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    let rewrite = |value: &Value| {
        fs::write(&path, value.to_string()).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(time))
            .unwrap();
    };
    let resolve = |cache: &mut OtterCanvasDocumentCache| {
        cache
            .newer_checkpoint(&path, 7)
            .unwrap_or_else(|| cache.serialized(&path, &live_bytes, &live, &None))
    };
    let current = resolve(&mut cache);
    assert!(std::sync::Arc::ptr_eq(&current, &resolve(&mut cache)));
    assert!(cache.newer_checkpoint(&path, 6).is_none());
    assert!(cache.newer_checkpoint(&path, 5).is_some());
    let mut newer = checkpoint_fixture(8, 1);
    rewrite(&newer);
    let disk = resolve(&mut cache);
    assert_ne!(disk.snapshot.revision, current.snapshot.revision);
    assert!(std::sync::Arc::ptr_eq(&disk, &resolve(&mut cache)));
    newer["stickers"][0]["id"] = Value::from("pin-1");
    rewrite(&newer);
    assert_eq!(resolve(&mut cache).snapshot.nodes[0].id, "pin-1");
    assert!(cache.newer_checkpoint(&path, 8).is_none());
    newer["documentSchemaVersion"] = Value::from(2);
    rewrite(&newer);
    assert_eq!(resolve(&mut cache).snapshot, current.snapshot);
    fs::write(&path, b"{").unwrap();
    assert_eq!(resolve(&mut cache).snapshot, current.snapshot);
    rewrite(&checkpoint_fixture(9, 2));
    assert_eq!(resolve(&mut cache).snapshot.nodes.len(), 2);
}

#[test]
fn checkpoint_revalidates_preview_files_even_when_disk_bytes_match() {
    let dir = tempfile::tempdir().unwrap();
    let mut disk = checkpoint_fixture(8, 1);
    disk["stickers"][0]["src"] = Value::from("images/a.png");
    let path = write_session(dir.path(), &disk.to_string());
    let mut cache = OtterCanvasDocumentCache::default();
    let before = cache.newer_checkpoint(&path, 7).unwrap();
    assert!(!before.snapshot.nodes[0].preview_available);
    fs::write(path.parent().unwrap().join("images/a.png"), b"first").unwrap();
    let after = cache.newer_checkpoint(&path, 7).unwrap();
    assert!(after.snapshot.nodes[0].preview_available);
    assert_ne!(before.snapshot.revision, after.snapshot.revision);
}

#[test]
fn checkpoint_caps_retained_bytes_and_drops_invalid_or_missing_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut cache = OtterCanvasDocumentCache::default();
    let mut bytes = serde_json::to_vec(&checkpoint_fixture(6, 0)).unwrap();
    bytes.resize(MAX_SUPERSEDED_CHECKPOINT_BYTES, b' ');
    fs::write(&path, &bytes).unwrap();
    assert!(cache.newer_checkpoint(&path, 7).is_none());
    assert_eq!(cache.superseded.as_ref().unwrap().bytes.len(), bytes.len());
    bytes.push(b' ');
    fs::write(&path, &bytes).unwrap();
    assert!(cache.newer_checkpoint(&path, 7).is_none());
    assert!(cache.superseded.is_none());
    assert!(cache.newer_checkpoint(&path, 5).is_some());

    fs::write(&path, checkpoint_fixture(6, 0).to_string()).unwrap();
    assert!(cache.newer_checkpoint(&path, 7).is_none());
    assert!(cache.superseded.is_some());
    assert!(cache
        .newer_checkpoint(&dir.path().join("missing.json"), 7)
        .is_none());
    assert!(cache.superseded.is_none());
    let mut deep = checkpoint_fixture(8, 0);
    let mut nested = Value::Null;
    for _ in 0..MAX_OTTER_SESSION_DEPTH + 1 {
        nested = Value::Array(vec![nested]);
    }
    deep["extra"] = nested;
    let bytes = serde_json::to_vec(&deep).unwrap();
    fs::write(&path, &bytes).unwrap();
    cache.serialized(&path, &bytes, &deep, &modified_at_millis(&path));
    assert!(cache.newer_checkpoint(&path, 7).is_none());
    assert!(cache.superseded.is_none());
    assert!(matches!(cache.read(&path), Err(OtterCanvasError::Limit(_))));
}

#[test]
fn checkpoint_first_read_is_parsed_before_retrying_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let first = checkpoint_fixture(6, 1);
    let bytes = serde_json::to_vec(&first).unwrap();
    let parsed = read_session_value_starting_with(&path, Some(bytes))
        .unwrap()
        .unwrap();
    assert_eq!(parsed.1, first);
    let repaired = checkpoint_fixture(8, 1);
    fs::write(&path, repaired.to_string()).unwrap();
    let retried = read_session_value_starting_with(&path, Some(b"{".to_vec()))
        .unwrap()
        .unwrap();
    assert_eq!(retried.1, repaired);
}

#[test]
#[ignore = "manual local disk benchmark; excludes desktop probe and HTTP"]
fn checkpoint_poll_cost() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    for count in [64, 1024] {
        let live = checkpoint_fixture(7, count);
        let bytes = serde_json::to_vec(&live).unwrap();
        for rev in [6, 8] {
            fs::write(&path, checkpoint_fixture(rev, count).to_string()).unwrap();
            let mut cache = OtterCanvasDocumentCache::default();
            let mut load = || {
                cache
                    .newer_checkpoint(&path, 7)
                    .unwrap_or_else(|| cache.serialized(&path, &bytes, &live, &None))
            };
            let first = load();
            let mut samples = Vec::new();
            for _ in 0..41 {
                let start = std::time::Instant::now();
                let result = load();
                samples.push(start.elapsed());
                assert!(std::sync::Arc::ptr_eq(&first, &result));
            }
            samples.sort_unstable();
            eprintln!(
                "nodes={count} bytes={} disk={rev} median={:?} p95={:?}",
                bytes.len(),
                samples[20],
                samples[38]
            );
        }
    }
}
