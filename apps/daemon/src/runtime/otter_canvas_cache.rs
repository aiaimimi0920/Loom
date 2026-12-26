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
    for (node_id, state) in statuses {
        if let Some(data_url) = &state.preview_data_url {
            document.override_preview_source(
                node_id,
                otter_canvas::OtterCanvasPreviewSource::DataUrl(Arc::clone(data_url)),
                state.preview_cache_token.as_deref(),
            );
        }
    }
    if let Some(overlay_revision) = otter_canvas_overlay_revision(&document.snapshot, statuses) {
        document.snapshot.revision =
            format!("{}-rt-{overlay_revision}", document.snapshot.revision);
    }
}

struct ReconciledOtterCanvas {
    base: Arc<otter_canvas::OtterCanvasDocument>,
    probe_started_at: Instant,
    probe: otter_canvas::LiveDesktopProbeSnapshot,
    document: Arc<otter_canvas::OtterCanvasDocument>,
}

// Each layer keeps only the currently active document.
#[derive(Default)]
struct ActiveOtterCanvasCache {
    base: otter_canvas::OtterCanvasDocumentCache,
    live_reconciled: Option<ReconciledOtterCanvas>,
    overlay: Option<(
        Arc<otter_canvas::OtterCanvasDocument>,
        HashMap<String, OtterCanvasRuntimeNodeState>,
        Arc<otter_canvas::OtterCanvasDocument>,
    )>,
}
static ACTIVE_OTTER_CANVAS_CACHE: OnceLock<Mutex<ActiveOtterCanvasCache>> = OnceLock::new();

fn load_active_otter_canvas_document() -> Result<Arc<otter_canvas::OtterCanvasDocument>> {
    let session_path = otter_session_path();
    let requested_at = Instant::now();
    let mut cache = ACTIVE_OTTER_CANVAS_CACHE
        .get_or_init(|| Mutex::new(ActiveOtterCanvasCache::default()))
        .lock()
        .map_err(|_| anyhow::anyhow!("Otter canvas cache lock poisoned"))?;
    let live = otter_live_workflow_snapshots()
        .lock()
        .map_err(|_| anyhow::anyhow!("Otter live snapshot lock poisoned"))?;
    let active_live = live
        .get(HOOK_LIVE_WORKFLOW_ID)
        .filter(|s| s.source_path == session_path);
    let persisted_base = if let Some(snapshot) = active_live {
        cache
            .base
            .newer_checkpoint(&session_path, snapshot.document_revision)
            .unwrap_or_else(|| {
                cache.base.serialized(
                    &snapshot.source_path,
                    &snapshot.bytes,
                    &snapshot.root,
                    &snapshot.updated_at,
                )
            })
    } else {
        cache.base.read(&session_path)?
    };
    drop(live);
    // Check host isolation before even considering a shared observation.
    let base = match local_otter_desktop_probe() {
        Some(probe) => cache.refresh(persisted_base, requested_at, probe),
        None => {
            cache.live_reconciled = None;
            persisted_base
        }
    };
    let statuses = otter_canvas_runtime_statuses()
        .lock()
        .map_err(|_| anyhow::anyhow!("Otter canvas status lock poisoned"))?;
    Ok(cache.with_overlays(base, &statuses))
}

impl ActiveOtterCanvasCache {
    fn refresh(
        &mut self,
        persisted_base: Arc<otter_canvas::OtterCanvasDocument>,
        requested_at: Instant,
        probe: impl FnOnce() -> Option<otter_canvas::LiveDesktopProbeSnapshot>,
    ) -> Arc<otter_canvas::OtterCanvasDocument> {
        // Only readers already waiting when enumeration began can share it. A hit
        // must not move the cutoff forward, even if the queue never drains.
        if let Some(prior) = &self.live_reconciled {
            if requested_at < prior.probe_started_at && Arc::ptr_eq(&prior.base, &persisted_base) {
                return Arc::clone(&prior.document);
            }
        }
        let probe_started_at = Instant::now();
        let Some(probe) = probe() else {
            self.live_reconciled = None;
            return persisted_base;
        };
        // Compare the actual inputs before matching windows and rebuilding the graph.
        // A revision alone does not cover the full preview payload.
        if let Some(prior) = &mut self.live_reconciled {
            if Arc::ptr_eq(&prior.base, &persisted_base) && prior.probe == probe {
                prior.probe_started_at = probe_started_at;
                return Arc::clone(&prior.document);
            }
        }
        self.live_reconciled = None;
        let Some(reconciled) = otter_canvas::OtterCanvasDocument::reconcile_with_live_windows(
            Some(&persisted_base),
            &probe,
        ) else {
            return persisted_base;
        };
        let document = Arc::new(reconciled);
        // Don't retain more captured images than the native cache or unbounded link lists.
        if probe.visible_windows.len() <= MAX_OTTER_LIVE_PREVIEWS
            && probe.live_links.len() <= MAX_OTTER_LIVE_PREVIEWS * MAX_OTTER_LIVE_PREVIEWS
        {
            self.live_reconciled = Some(ReconciledOtterCanvas {
                base: persisted_base,
                probe_started_at,
                probe,
                document: Arc::clone(&document),
            });
        }
        document
    }

    fn with_overlays(
        &mut self,
        base: Arc<otter_canvas::OtterCanvasDocument>,
        statuses: &HashMap<String, OtterCanvasRuntimeNodeState>,
    ) -> Arc<otter_canvas::OtterCanvasDocument> {
        if statuses.is_empty() {
            self.overlay = None;
            return base;
        }
        if let Some((prior_base, prior_statuses, document)) = self.overlay.as_ref() {
            if Arc::ptr_eq(prior_base, &base) && prior_statuses == statuses {
                return Arc::clone(document);
            }
        }
        let mut document = (*base).clone();
        apply_otter_canvas_runtime_overlays(&mut document, statuses);
        let document = Arc::new(document);
        self.overlay = Some((base, statuses.clone(), Arc::clone(&document)));
        document
    }
}
