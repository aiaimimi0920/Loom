#[test]
fn active_canvas_cache_shares_documents_and_invalidates_all_runtime_overlays() {
    let _guard = lock_ignoring_poison(&ENV_LOCK);
    clear_otter_canvas_runtime_state(None);
    let source = unique_temp_dir("active-canvas-cache").join("session.json");
    let _source_guard = TestEnvOverride::canvas_session(&source);
    let root = json!({"stickers": [{"id": "a", "type": "sticker"}], "links": []});
    store_otter_live_workflow_snapshot(&source, HOOK_LIVE_WORKFLOW_ID, &root).unwrap();
    let first = load_active_otter_canvas_document().unwrap();
    assert!(Arc::ptr_eq(
        &first,
        &load_active_otter_canvas_document().unwrap()
    ));
    {
        let mut statuses = otter_canvas_runtime_statuses().lock().unwrap();
        statuses.insert(
            "a".to_owned(),
            OtterCanvasRuntimeNodeState {
                status: "processing".to_owned(),
                ..Default::default()
            },
        );
    }
    let processing = load_active_otter_canvas_document().unwrap();
    assert_eq!(processing.snapshot.nodes[0].status, "processing");
    assert!(Arc::ptr_eq(
        &processing,
        &load_active_otter_canvas_document().unwrap()
    ));
    {
        let mut statuses = otter_canvas_runtime_statuses().lock().unwrap();
        let status = statuses.get_mut("a").unwrap();
        status.status = "ready".to_owned();
        status.preview_data_url = Some("data:image/png;base64,aGVsbG8=".to_owned());
        status.preview_cache_token = Some("new-image".to_owned());
    }
    let complete = load_active_otter_canvas_document().unwrap();
    assert_eq!(complete.snapshot.nodes[0].status, "ready");
    assert!(complete.snapshot.nodes[0].preview_available);
    assert_ne!(complete.snapshot.revision, processing.snapshot.revision);
    otter_canvas_runtime_statuses().lock().unwrap().clear();
    let cleared = load_active_otter_canvas_document().unwrap();
    assert!(!cleared.snapshot.nodes[0].preview_available);
    assert!(Arc::ptr_eq(&first, &cleared));
    clear_otter_canvas_runtime_state(None);
}

#[test]
fn otter_canvas_switches_to_the_resolved_session_before_comparing_revisions() {
    let _guard = lock_ignoring_poison(&ENV_LOCK);
    clear_otter_canvas_runtime_state(None);
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("session.json");
    let other = dir.path().join("workspace.json");
    let document = |id: &str, rev: u64| {
        json!({
            "documentSchemaVersion": 1, "documentRevision": rev,
            "stickers": [{"id": id, "type": "sticker"}], "links": []
        })
    };
    let write = |path: &Path, id, rev| fs::write(path, document(id, rev).to_string()).unwrap();
    let _source_guard = TestEnvOverride::canvas_session(&first);
    store_otter_live_workflow_snapshot(&first, HOOK_LIVE_WORKFLOW_ID, &document("live", 7))
        .unwrap();
    write(&first, "old", 6);
    let active = || {
        load_active_otter_canvas_document().unwrap().snapshot.nodes[0]
            .id
            .clone()
    };
    assert_eq!(active(), "live");
    write(&first, "new", 8);
    assert_eq!(active(), "new");
    write(&other, "different", 1);
    let _other_guard = TestEnvOverride::canvas_session(&other);
    assert_eq!(active(), "different");
    assert!(matches!(
        persist_otter_canvas_live_node_patch("live", &OtterCanvasPersistPatch::default()),
        Err(OtterCanvasPersistError::SnapshotUnavailable)
    ));
    drop(_other_guard);
    let mut invalid = document("live", 7);
    let mut nested = Value::Null;
    for _ in 0..40 {
        nested = json!([nested]);
    }
    invalid["nested"] = nested;
    let before = invalid.to_string();
    fs::write(&first, &before).unwrap();
    assert!(matches!(
        persist_otter_canvas_live_node_patch("live", &OtterCanvasPersistPatch::default()),
        Err(OtterCanvasPersistError::UnsupportedDocument(_))
    ));
    assert_eq!(fs::read_to_string(&first).unwrap(), before);
    clear_otter_canvas_runtime_state(None);
}
