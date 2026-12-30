// Queue every reader before releasing the cache, without scheduling sleeps.
fn queued_canvas_readers(
    readers: usize,
    probe: impl Fn() -> otter_canvas::LiveDesktopProbeSnapshot + Sync,
) -> (usize, Duration) {
    let (base, _) = active_canvas_fixture(0, 0);
    let cache = Mutex::new(ActiveOtterCanvasCache::default());
    let queued = std::sync::Barrier::new(readers + 1);
    let calls = AtomicUsize::new(0);
    thread::scope(|scope| {
        let locked = cache.lock().unwrap();
        let handles: Vec<_> = (0..readers)
            .map(|_| {
                scope.spawn(|| {
                    let requested_at = Instant::now();
                    queued.wait();
                    cache
                        .lock()
                        .unwrap()
                        .refresh(base.clone(), requested_at, || {
                            calls.fetch_add(1, Ordering::Relaxed);
                            Some(probe())
                        })
                })
            })
            .collect();
        queued.wait();
        let start = Instant::now();
        drop(locked);
        let documents: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        let elapsed = start.elapsed();
        assert_eq!(documents[0].snapshot.nodes.len(), 1);
        assert!(documents.iter().all(|doc| Arc::ptr_eq(doc, &documents[0])));
        (calls.load(Ordering::Relaxed), elapsed)
    })
}

#[test]
fn active_canvas_queued_readers_share_one_observation() {
    let (_, probe) = active_canvas_fixture(1, 4);
    assert_eq!(queued_canvas_readers(8, || probe.clone()).0, 1);
}

#[test]
fn active_canvas_queue_hit_does_not_extend_the_observation() {
    let (base, mut probe) = active_canvas_fixture(1, 4);
    let mut cache = ActiveOtterCanvasCache::default();
    let queued = Instant::now() - Duration::from_secs(1);
    let mut during = None;
    let first = cache.refresh(base.clone(), queued, || {
        during = Some(Instant::now());
        Some(probe.clone())
    });
    let shared = cache.refresh(base.clone(), queued, || panic!("redundant enumeration"));
    assert!(Arc::ptr_eq(&first, &shared));
    probe.visible_windows[0].x = 42;
    let moved = cache.refresh(base.clone(), during.unwrap(), || Some(probe.clone()));
    assert_eq!(moved.snapshot.nodes[0].x, 42.0);
    let cutoff = cache.live_reconciled.as_ref().unwrap().probe_started_at;
    probe.visible_windows.clear();
    let closed = cache.refresh(base, cutoff, || Some(probe));
    assert!(closed.snapshot.nodes.is_empty());
}

#[test]
fn active_canvas_unchanged_observation_serves_the_next_batch() {
    let (base, probe) = active_canvas_fixture(1, 4);
    let mut cache = ActiveOtterCanvasCache::default();
    let first = cache.reconcile(base.clone(), Some(probe.clone()));
    let queued = Instant::now() - Duration::from_secs(1);
    cache.live_reconciled.as_mut().unwrap().probe_started_at = queued;
    let second = cache.refresh(base.clone(), queued, || Some(probe));
    let shared = cache.refresh(base, queued, || panic!("redundant enumeration"));
    assert!(Arc::ptr_eq(&first, &second));
    assert!(Arc::ptr_eq(&second, &shared));
}

#[test]
fn active_canvas_queue_rechecks_document_identity_and_probe_loss() {
    let (base, probe) = active_canvas_fixture(1, 4);
    let mut cache = ActiveOtterCanvasCache::default();
    let queued = Instant::now() - Duration::from_secs(1);
    cache.refresh(base.clone(), queued, || Some(probe.clone()));
    let replacement = Arc::new((*base).clone());
    let fallback = cache.refresh(replacement.clone(), queued, || None);
    assert!(Arc::ptr_eq(&replacement, &fallback));
    assert!(cache.live_reconciled.is_none());
    let recovered = cache.refresh(base.clone(), queued, || Some(probe));
    assert!(!Arc::ptr_eq(&base, &recovered));
    let statuses = HashMap::from([(
        "pin-0".to_owned(),
        OtterCanvasRuntimeNodeState {
            status: "processing".to_owned(),
            ..Default::default()
        },
    )]);
    let shared = cache.refresh(base, queued, || panic!("redundant enumeration"));
    let processing = cache.with_overlays(shared, &statuses);
    assert_eq!(processing.snapshot.nodes[0].status, "processing");
    assert_eq!(recovered.snapshot.nodes[0].status, "ready");
}

#[test]
fn active_canvas_preview_preserves_png_bytes_and_rejects_bad_size() {
    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder as _};

    let rgba = [7, 8, 9, 255, 10, 20, 30, 0];
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&rgba, 2, 1, ExtendedColorType::Rgba8)
        .unwrap();
    let expected = format!("data:image/png;base64,{}", BASE64.encode(&png));
    assert_eq!(
        encode_otter_live_preview(2, 1, &rgba).unwrap().as_ref(),
        expected
    );
    assert!(encode_otter_live_preview(1, 1, &rgba).is_none());
}

#[test]
#[ignore = "manual queue benchmark; synthetic window enumeration, no desktop access"]
fn active_canvas_queued_refresh_cost() {
    let (_, probe) = active_canvas_fixture(1, 4);
    let mut rgba = vec![0u8; 640 * 360 * 4];
    for (index, px) in rgba.chunks_exact_mut(4).enumerate() {
        let x = index % 640;
        let y = index / 640;
        px.copy_from_slice(&[x as u8, y as u8, (x ^ y) as u8, 255]);
    }
    let url = encode_otter_live_preview(640, 360, &rgba).unwrap();
    for changed in [false, true] {
        let mut samples = Vec::new();
        let mut total = 0;
        for _ in 0..7 {
            let (calls, elapsed) = queued_canvas_readers(8, || {
                let mut observed = probe.clone();
                observed.visible_windows[0].preview_data_url = if changed {
                    Some(encode_otter_live_preview(640, 360, &rgba).unwrap())
                } else {
                    Some(url.clone())
                };
                observed
            });
            total += calls;
            samples.push(elapsed);
        }
        samples.sort_unstable();
        eprintln!(
            "encode_each_probe={changed} probes={total}/56 median={:?}",
            samples[3]
        );
    }
}
