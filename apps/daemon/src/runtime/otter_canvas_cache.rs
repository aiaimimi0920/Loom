// Cached immutable Otter canvas and coherent runtime overlay projection.
fn otter_canvas_overlay_revision(
    snapshot: &otter_canvas::OtterCanvasSnapshot,
    statuses: &HashMap<String, OtterCanvasRuntimeNodeState>,
) -> Option<String> {
    let mut tokens = snapshot
        .nodes
        .iter()
        .filter_map(|node| {
            statuses.get(&node.id).map(|state| {
                format!(
                    "{}:{}:{:?}:{:?}:{:?}:{:?}",
                    node.id,
                    state.status,
                    state.error_message,
                    state.preview_cache_token,
                    state.selected_result_index,
                    state
                        .result_candidates
                        .iter()
                        .map(|candidate| (&candidate.index, &candidate.image_url))
                        .collect::<Vec<_>>()
                )
            })
        })
        .collect::<Vec<_>>();
    if tokens.is_empty() {
        return None;
    }
    tokens.sort();
    let mut hasher = DefaultHasher::new();
    for token in tokens {
        token.hash(&mut hasher);
    }
    Some(format!("{:016x}", hasher.finish()))
}

fn apply_otter_canvas_runtime_overlays(
    document: &mut otter_canvas::OtterCanvasDocument,
    statuses: &HashMap<String, OtterCanvasRuntimeNodeState>,
) {
    for node in &mut document.snapshot.nodes {
        let Some(state) = statuses.get(&node.id) else {
            continue;
        };
        node.status = state.status.clone();
        node.error_message = state.error_message.clone();
        node.result_candidates = state.result_candidates.clone();
        node.selected_result_index = state.selected_result_index;
    }
    let preview_overrides = statuses
        .iter()
        .filter_map(|(node_id, state)| {
            state.preview_data_url.as_ref().map(|data_url| {
                (
                    node_id.clone(),
                    data_url.clone(),
                    state.preview_cache_token.clone(),
                )
            })
        })
        .collect::<Vec<_>>();
    for (node_id, data_url, cache_token) in preview_overrides {
        document.override_preview_source(
            &node_id,
            otter_canvas::OtterCanvasPreviewSource::DataUrl(data_url),
            cache_token.as_deref(),
        );
    }
    if let Some(overlay_revision) = otter_canvas_overlay_revision(&document.snapshot, statuses) {
        document.snapshot.revision =
            format!("{}-rt-{overlay_revision}", document.snapshot.revision);
    }
}

// The base cache and overlay cache each keep just the currently active document.
#[derive(Default)]
struct ActiveOtterCanvasCache {
    base: otter_canvas::OtterCanvasDocumentCache,
    live_reconciled: Option<Arc<otter_canvas::OtterCanvasDocument>>,
    overlay: Option<(
        Arc<otter_canvas::OtterCanvasDocument>,
        HashMap<String, OtterCanvasRuntimeNodeState>,
        Arc<otter_canvas::OtterCanvasDocument>,
    )>,
}
static ACTIVE_OTTER_CANVAS_CACHE: OnceLock<Mutex<ActiveOtterCanvasCache>> = OnceLock::new();

fn load_active_otter_canvas_document() -> Result<Arc<otter_canvas::OtterCanvasDocument>> {
    let session_path = otter_session_path();
    let mut cache = ACTIVE_OTTER_CANVAS_CACHE
        .get_or_init(|| Mutex::new(ActiveOtterCanvasCache::default()))
        .lock()
        .map_err(|_| anyhow::anyhow!("Otter canvas cache lock poisoned"))?;
    let live = otter_live_workflow_snapshots()
        .lock()
        .map_err(|_| anyhow::anyhow!("Otter live snapshot lock poisoned"))?;
    let persisted_base = if let Some(snapshot) = live.get(HOOK_LIVE_WORKFLOW_ID) {
        let disk_is_newer = snapshot.source_path == session_path
            && session_path.is_file()
            && fs::read_to_string(&session_path)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|root| otter_session_document_revision(&root).ok())
                .is_some_and(|disk_rev| disk_rev > snapshot.document_revision);
        if disk_is_newer {
            cache.base.read(&session_path)?
        } else {
            cache.base.serialized(
                &snapshot.source_path,
                &snapshot.bytes,
                &snapshot.root,
                &snapshot.updated_at,
            )
        }
    } else {
        cache.base.read(&session_path)?
    };
    drop(live);
    let base = if let Some(probe) = probe_local_otter_desktop_windows(&session_path) {
        if let Some(reconciled) = otter_canvas::OtterCanvasDocument::reconcile_with_live_windows(
            Some(persisted_base.as_ref()),
            &probe,
        ) {
            if let Some(prior) = cache.live_reconciled.as_ref() {
                if prior.snapshot.revision == reconciled.snapshot.revision {
                    Arc::clone(prior)
                } else {
                    let next = Arc::new(reconciled);
                    cache.live_reconciled = Some(Arc::clone(&next));
                    next
                }
            } else {
                let next = Arc::new(reconciled);
                cache.live_reconciled = Some(Arc::clone(&next));
                next
            }
        } else {
            cache.live_reconciled = None;
            persisted_base
        }
    } else {
        cache.live_reconciled = None;
        persisted_base
    };
    let statuses = otter_canvas_runtime_statuses()
        .lock()
        .map_err(|_| anyhow::anyhow!("Otter canvas status lock poisoned"))?;
    if statuses.is_empty() {
        cache.overlay = None;
        return Ok(base);
    }
    if let Some((prior_base, prior_statuses, document)) = cache.overlay.as_ref() {
        if Arc::ptr_eq(prior_base, &base) && prior_statuses == &*statuses {
            return Ok(Arc::clone(document));
        }
    }
    let mut document = (*base).clone();
    apply_otter_canvas_runtime_overlays(&mut document, &statuses);
    let document = Arc::new(document);
    cache.overlay = Some((base, statuses.clone(), Arc::clone(&document)));
    Ok(document)
}
