include!("otter_canvas_queue.rs");
include!("otter_canvas_preview.rs");

impl ActiveOtterCanvasCache {
    fn reconcile(
        &mut self,
        base: Arc<otter_canvas::OtterCanvasDocument>,
        probe: Option<otter_canvas::LiveDesktopProbeSnapshot>,
    ) -> Arc<otter_canvas::OtterCanvasDocument> {
        self.refresh(base, Instant::now(), || probe)
    }
}

fn active_canvas_fixture(
    count: i32,
    preview_bytes: usize,
) -> (
    Arc<otter_canvas::OtterCanvasDocument>,
    otter_canvas::LiveDesktopProbeSnapshot,
) {
    let src = format!("data:image/png;base64,{}", "A".repeat(preview_bytes));
    let stickers = (0..count).map(|i| json!({
        "id":format!("pin-{i}"), "type":"sticker", "x":i*160, "y":0, "w":120, "h":100, "src":src
    })).collect::<Vec<_>>();
    let root = json!({"stickers":stickers, "links":[]});
    let base = otter_canvas::OtterCanvasDocument::from_serialized_root(
        Path::new("workspace.json"),
        serde_json::to_vec(&root).unwrap(),
        root,
        None,
    );
    assert_eq!(base.snapshot.nodes.len(), count as usize);
    if count > 0 && preview_bytes > 0 {
        assert!(base.preview_source("pin-0").is_some());
    }
    let probe = otter_canvas::LiveDesktopProbeSnapshot {
        otter_running: true,
        visible_windows: (0..count)
            .map(|i| otter_canvas::LiveDesktopWindowObservation {
                window_id: i as u64 + 1,
                x: i * 160,
                y: 0,
                width: 120,
                height: 100,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    (Arc::new(base), probe)
}

#[test]
fn active_canvas_tracks_movement_closure_and_probe_loss() {
    let (base, mut probe) = active_canvas_fixture(1, 4);
    let mut cache = ActiveOtterCanvasCache::default();
    let first = cache.reconcile(base.clone(), Some(probe.clone()));
    assert!(Arc::ptr_eq(
        &first,
        &cache.reconcile(base.clone(), Some(probe.clone()))
    ));
    probe.visible_windows[0].x = 42;
    let moved = cache.reconcile(base.clone(), Some(probe.clone()));
    assert_eq!(first.snapshot.nodes[0].x, 0.0);
    assert_eq!(moved.snapshot.nodes[0].x, 42.0);
    assert_eq!(moved.snapshot.nodes[0].id, "pin-0");
    probe.visible_windows.clear();
    let closed = cache.reconcile(base.clone(), Some(probe.clone()));
    assert!(closed.snapshot.available && closed.snapshot.nodes.is_empty());
    assert!(Arc::ptr_eq(&base, &cache.reconcile(base.clone(), None)));
    assert!(cache.live_reconciled.is_none());
    cache.reconcile(base.clone(), Some(probe.clone()));
    probe.otter_running = false;
    assert!(Arc::ptr_eq(
        &base,
        &cache.reconcile(base.clone(), Some(probe))
    ));
    assert!(cache.live_reconciled.is_none());
}

#[test]
fn active_canvas_refresh_uses_exact_inputs_even_with_the_same_revision() {
    let (base, mut probe) = active_canvas_fixture(1, 4);
    let mut cache = ActiveOtterCanvasCache::default();
    let first = cache.reconcile(base.clone(), Some(probe.clone()));
    let mut changed = (*base).clone();
    changed.snapshot.nodes[0].label = "changed".to_owned();
    let next = cache.reconcile(Arc::new(changed), Some(probe.clone()));
    assert_eq!(first.snapshot.revision, next.snapshot.revision);
    assert_eq!(next.snapshot.nodes[0].label, "changed");
    assert_ne!(first.snapshot.nodes[0].label, "changed");

    let (empty, _) = active_canvas_fixture(0, 0);
    let capture =
        |doc: &otter_canvas::OtterCanvasDocument| match doc.preview_source("otter-live-1").unwrap()
        {
            otter_canvas::OtterCanvasPreviewSource::DataUrl(url) => Arc::clone(url),
            _ => panic!("expected a captured preview"),
        };
    let a: Arc<str> = "data:image/png;base64,YQ==".into();
    let b: Arc<str> = "data:image/png;base64,Yg==".into();
    probe.visible_windows[0].preview_data_url = Some(a.clone());
    let first = cache.reconcile(empty.clone(), Some(probe.clone()));
    probe.visible_windows[0].preview_data_url = Some(b.clone());
    let next = cache.reconcile(empty, Some(probe));
    assert_eq!(first.snapshot.revision, next.snapshot.revision);
    assert!(Arc::ptr_eq(&a, &capture(&first)));
    assert!(Arc::ptr_eq(&b, &capture(&next)));
}

#[test]
fn active_canvas_overlays_share_images_but_not_mutable_node_state() {
    let (base, probe) = active_canvas_fixture(1, 4);
    let mut cache = ActiveOtterCanvasCache::default();
    let live = cache.reconcile(base.clone(), Some(probe));
    let mut statuses = HashMap::from([(
        "pin-0".to_owned(),
        OtterCanvasRuntimeNodeState {
            status: "processing".to_owned(),
            ..Default::default()
        },
    )]);
    let processing = cache.with_overlays(live.clone(), &statuses);
    let replacement: Arc<str> = "data:image/png;base64,YQ==".into();
    let state = statuses.get_mut("pin-0").unwrap();
    state.status = "ready".to_owned();
    state.preview_data_url = Some(replacement.clone());
    state.preview_cache_token = Some("result".to_owned());
    let ready = cache.with_overlays(live.clone(), &statuses);
    assert_eq!(processing.snapshot.nodes[0].status, "processing");
    assert_eq!(ready.snapshot.nodes[0].status, "ready");
    fn image(doc: &otter_canvas::OtterCanvasDocument) -> &Arc<str> {
        match doc.preview_source("pin-0").unwrap() {
            otter_canvas::OtterCanvasPreviewSource::DataUrl(url) => url,
            _ => panic!("expected inline preview"),
        }
    }
    assert!(Arc::ptr_eq(image(&base), image(&live)));
    assert!(Arc::ptr_eq(image(&base), image(&processing)));
    assert!(Arc::ptr_eq(&replacement, image(&ready)));
    assert_ne!(image(&processing), image(&ready));
}

#[test]
fn active_canvas_oversized_probe_is_reconciled_but_not_retained() {
    let (base, probe) = active_canvas_fixture(MAX_OTTER_LIVE_PREVIEWS as i32 + 1, 4);
    let mut cache = ActiveOtterCanvasCache::default();
    let live = cache.reconcile(base, Some(probe));
    assert_eq!(live.snapshot.nodes.len(), MAX_OTTER_LIVE_PREVIEWS + 1);
    assert!(cache.live_reconciled.is_none());
}

#[test]
#[ignore = "manual live canvas refresh benchmark; excludes native capture and JSON parsing"]
fn active_canvas_refresh_cost() {
    fn measure(name: &str, mut refresh: impl FnMut() -> Arc<otter_canvas::OtterCanvasDocument>) {
        for _ in 0..5 {
            std::hint::black_box(refresh());
        }
        let mut samples = Vec::with_capacity(101);
        for _ in 0..101 {
            let start = std::time::Instant::now();
            std::hint::black_box(refresh());
            samples.push(start.elapsed());
        }
        samples.sort_unstable();
        eprintln!("{name}: median={:?} p95={:?}", samples[50], samples[95]);
    }
    let (base, mut probe) = active_canvas_fixture(32, 128 * 1024);
    let mut cache = ActiveOtterCanvasCache::default();
    let live = cache.reconcile(base.clone(), Some(probe.clone()));
    assert_eq!(live.snapshot.nodes.len(), 32);
    assert!(live.preview_source("pin-0").is_some());
    measure("unchanged", || {
        cache.reconcile(base.clone(), Some(probe.clone()))
    });
    measure("moving", || {
        probe.visible_windows[0].x ^= 8;
        cache.reconcile(base.clone(), Some(probe.clone()))
    });
    let mut statuses =
        HashMap::from([("pin-0".to_owned(), OtterCanvasRuntimeNodeState::default())]);
    measure("status-only", || {
        let status = &mut statuses.get_mut("pin-0").unwrap().status;
        *status = if status == "ready" {
            "processing"
        } else {
            "ready"
        }
        .to_owned();
        cache.with_overlays(live.clone(), &statuses)
    });
}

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
        status.preview_data_url = Some("data:image/png;base64,aGVsbG8=".into());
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
