// Reconciles persisted Otter session metadata with live visible desktop windows so closed
// stickers disappear immediately and uncheckpointed/moved pins appear at live coordinates.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OtterCoordinateSpace {
    pub origin_x: i32,
    pub origin_y: i32,
    pub scale: f64,
}

impl Default for OtterCoordinateSpace {
    fn default() -> Self {
        Self {
            origin_x: 0,
            origin_y: 0,
            scale: 1.0,
        }
    }
}

impl OtterCoordinateSpace {
    pub(crate) fn normalized_scale(self) -> f64 {
        if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    pub(crate) fn physical_to_logical(
        self,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> OtterCanvasBounds {
        let scale = self.normalized_scale();
        OtterCanvasBounds {
            x: (f64::from(x) - f64::from(self.origin_x)) / scale,
            y: (f64::from(y) - f64::from(self.origin_y)) / scale,
            width: (f64::from(width) / scale).max(MIN_NODE_SIZE),
            height: (f64::from(height) / scale).max(MIN_NODE_SIZE),
        }
    }

    pub(crate) fn physical_to_logical_bounds(
        self,
        physical: OtterCanvasBounds,
    ) -> OtterCanvasBounds {
        let scale = self.normalized_scale();
        OtterCanvasBounds {
            x: (physical.x - f64::from(self.origin_x)) / scale,
            y: (physical.y - f64::from(self.origin_y)) / scale,
            width: if physical.width > 0.0 {
                physical.width / scale
            } else {
                0.0
            },
            height: if physical.height > 0.0 {
                physical.height / scale
            } else {
                0.0
            },
        }
    }
}

fn parse_coordinate_space(root: &Value) -> OtterCoordinateSpace {
    let Some(space) = root.get("otterNativeCoordinateSpace") else {
        return OtterCoordinateSpace::default();
    };
    let origin = space.get("origin").and_then(Value::as_array);
    let origin_x = origin
        .and_then(|arr| arr.first())
        .and_then(Value::as_i64)
        .and_then(|val| i32::try_from(val).ok())
        .unwrap_or(0);
    let origin_y = origin
        .and_then(|arr| arr.get(1))
        .and_then(Value::as_i64)
        .and_then(|val| i32::try_from(val).ok())
        .unwrap_or(0);
    let scale = value_as_f64(space.get("scale"))
        .filter(|val| *val > 0.0)
        .unwrap_or(1.0);
    OtterCoordinateSpace {
        origin_x,
        origin_y,
        scale,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LiveDesktopWindowKind {
    #[default]
    Workspace,
    Live,
    Tile,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LiveDesktopWindowObservation {
    pub window_id: u64,
    pub kind: LiveDesktopWindowKind,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub pixel_digest: Option<String>,
    pub preview_data_url: Option<String>,
    pub input_port_count: Option<usize>,
    pub output_port_count: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LiveDesktopLinkObservation {
    pub from_window_id: u64,
    pub from_port_index: usize,
    pub to_window_id: u64,
    pub to_port_index: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LiveDesktopProbeSnapshot {
    pub otter_running: bool,
    pub visible_windows: Vec<LiveDesktopWindowObservation>,
    pub link_layer_active: Option<bool>,
    pub live_links: Vec<LiveDesktopLinkObservation>,
}

fn match_live_windows_to_base(
    logical_windows: &[OtterCanvasBounds],
    base_nodes: &[OtterCanvasNode],
) -> Vec<Option<usize>> {
    let mut assignments = vec![None; logical_windows.len()];
    let mut used_base = vec![false; base_nodes.len()];

    // Pass 1: exact or sub-4px logical frame match.
    for (win_idx, bounds) in logical_windows.iter().enumerate() {
        let mut best: Option<(usize, f64)> = None;
        for (base_idx, node) in base_nodes.iter().enumerate() {
            if used_base[base_idx] {
                continue;
            }
            let dx = (node.x - bounds.x).abs();
            let dy = (node.y - bounds.y).abs();
            let dw = (node.width - bounds.width).abs();
            let dh = (node.height - bounds.height).abs();
            if dx <= 4.0 && dy <= 4.0 && dw <= 4.0 && dh <= 4.0 {
                let score = dx + dy + dw + dh;
                if best.is_none_or(|(_, best_score)| score < best_score) {
                    best = Some((base_idx, score));
                }
            }
        }
        if let Some((base_idx, _)) = best {
            assignments[win_idx] = Some(base_idx);
            used_base[base_idx] = true;
        }
    }

    // Pass 2: preserve identity when a node is resized in place (e.g. upstream link image
    // propagation or corner resize before workspace.json finishes checkpointing).
    let mut anchored_pairs: Vec<(usize, usize, f64)> = Vec::new();
    for (win_idx, bounds) in logical_windows.iter().enumerate() {
        if assignments[win_idx].is_some() {
            continue;
        }
        for (base_idx, node) in base_nodes.iter().enumerate() {
            if used_base[base_idx] {
                continue;
            }
            let dx = (node.x - bounds.x).abs();
            let dy = (node.y - bounds.y).abs();
            if dx <= 10.0 && dy <= 10.0 {
                let dw = (node.width - bounds.width).abs();
                let dh = (node.height - bounds.height).abs();
                anchored_pairs.push((win_idx, base_idx, dx + dy + 0.05 * (dw + dh)));
            }
        }
    }
    anchored_pairs.sort_by(|left, right| left.2.total_cmp(&right.2));
    for (win_idx, base_idx, _) in anchored_pairs {
        if assignments[win_idx].is_none() && !used_base[base_idx] {
            assignments[win_idx] = Some(base_idx);
            used_base[base_idx] = true;
        }
    }

    // Pass 3: greedy closest-center match for dragged windows that kept their dimensions,
    // including when multiple linked stickers share identical (width, height).
    let mut sized_pairs: Vec<(usize, usize, f64)> = Vec::new();
    for (win_idx, bounds) in logical_windows.iter().enumerate() {
        if assignments[win_idx].is_some() {
            continue;
        }
        let win_cx = bounds.x + bounds.width / 2.0;
        let win_cy = bounds.y + bounds.height / 2.0;
        for (base_idx, node) in base_nodes.iter().enumerate() {
            if used_base[base_idx] {
                continue;
            }
            let dw = (node.width - bounds.width).abs();
            let dh = (node.height - bounds.height).abs();
            if dw <= 6.0 && dh <= 6.0 {
                let node_cx = node.x + node.width / 2.0;
                let node_cy = node.y + node.height / 2.0;
                let dist = (node_cx - win_cx).hypot(node_cy - win_cy) + dw + dh;
                sized_pairs.push((win_idx, base_idx, dist));
            }
        }
    }
    sized_pairs.sort_by(|left, right| left.2.total_cmp(&right.2));
    for (win_idx, base_idx, _) in sized_pairs {
        if assignments[win_idx].is_none() && !used_base[base_idx] {
            assignments[win_idx] = Some(base_idx);
            used_base[base_idx] = true;
        }
    }

    assignments
}

impl OtterCanvasDocument {
    pub(crate) fn physical_to_logical_bounds(
        &self,
        physical: OtterCanvasBounds,
    ) -> OtterCanvasBounds {
        self.coordinate_space.physical_to_logical_bounds(physical)
    }

    pub(crate) fn reconcile_with_live_windows(
        base: Option<&Self>,
        probe: &LiveDesktopProbeSnapshot,
    ) -> Option<Self> {
        if !probe.otter_running {
            return None;
        }
        let coordinate_space = base.map(|doc| doc.coordinate_space).unwrap_or_default();
        let groups = base.map(|doc| doc.groups.clone()).unwrap_or_default();
        let preview_roots = base
            .map(|doc| doc.preview_roots.clone())
            .unwrap_or_default();
        // Both the daemon and the desktop reuse the entire document on equal revisions.
        // An unchanged set of windows does not imply unchanged Art params, groups or preview roots.
        let mut rev_hasher = DefaultHasher::new();
        "live-reconciled-v3".hash(&mut rev_hasher);
        if let Some(doc) = base {
            doc.snapshot.revision.hash(&mut rev_hasher);
            doc.preview_roots.hash(&mut rev_hasher);
        }

        if probe.visible_windows.is_empty() {
            return Some(Self {
                snapshot: OtterCanvasSnapshot {
                    available: true,
                    revision: if base.is_some_and(|doc| doc.snapshot.available) {
                        format!("live-empty-{:016x}", rev_hasher.finish())
                    } else {
                        "live-empty".to_owned()
                    },
                    updated_at: base.and_then(|doc| doc.snapshot.updated_at.clone()),
                    workflow_id: None,
                    bounds: OtterCanvasBounds::default(),
                    nodes: Vec::new(),
                    edges: Vec::new(),
                    warnings: Vec::new(),
                },
                groups,
                preview_sources: HashMap::new(),
                preview_roots,
                coordinate_space,
            });
        }

        let logical_windows: Vec<OtterCanvasBounds> = probe
            .visible_windows
            .iter()
            .map(|win| coordinate_space.physical_to_logical(win.x, win.y, win.width, win.height))
            .collect();
        let base_nodes = base.map(|doc| doc.snapshot.nodes.as_slice()).unwrap_or(&[]);
        let matches = match_live_windows_to_base(&logical_windows, base_nodes);

        let mut nodes = Vec::with_capacity(probe.visible_windows.len());
        let mut preview_sources = HashMap::new();
        let mut seen_ids = HashSet::new();
        let mut window_to_node_id: HashMap<u64, String> = HashMap::new();
        let mut window_port_counts: HashMap<String, (Option<usize>, Option<usize>)> =
            HashMap::new();

        for (idx, win) in probe.visible_windows.iter().enumerate() {
            let bounds = logical_windows[idx];
            if let Some(base_idx) = matches[idx] {
                let mut node = base_nodes[base_idx].clone();
                if !seen_ids.insert(node.id.clone()) {
                    continue;
                }
                window_to_node_id.insert(win.window_id, node.id.clone());
                window_port_counts.insert(
                    node.id.clone(),
                    (win.input_port_count, win.output_port_count),
                );
                node.x = bounds.x;
                node.y = bounds.y;
                node.width = bounds.width;
                node.height = bounds.height;
                if let Some(existing) = base.and_then(|doc| doc.preview_source(&node.id)) {
                    // Persisted session nodes carry clean chrome-free full-resolution PNGs,
                    // upstream link propagation, and Art outputs; keep them over screen capture.
                    preview_sources.insert(node.id.clone(), existing.clone());
                } else if let Some(data_url) = win
                    .preview_data_url
                    .as_deref()
                    .filter(|url| preview_data_url_is_within_limit(url))
                {
                    let token = win.pixel_digest.as_deref().unwrap_or("live");
                    let short = &token[..token.len().min(16)];
                    node.preview_available = true;
                    node.preview_url = Some(format!(
                        "/v1/hook-bridge/canvas/nodes/{}/preview?v={short}",
                        encode_path_segment(&node.id)
                    ));
                    preview_sources.insert(
                        node.id.clone(),
                        OtterCanvasPreviewSource::DataUrl(data_url.to_owned()),
                    );
                }
                nodes.push(node);
            } else {
                let id = format!("otter-live-{:x}", win.window_id);
                if !seen_ids.insert(id.clone()) {
                    continue;
                }
                window_to_node_id.insert(win.window_id, id.clone());
                window_port_counts
                    .insert(id.clone(), (win.input_port_count, win.output_port_count));
                let kind_label = match win.kind {
                    LiveDesktopWindowKind::Workspace
                    | LiveDesktopWindowKind::Live
                    | LiveDesktopWindowKind::Tile => "Screenshot Node",
                };
                let (preview_available, preview_url) = if let Some(data_url) = win
                    .preview_data_url
                    .as_deref()
                    .filter(|url| preview_data_url_is_within_limit(url))
                {
                    let token = win.pixel_digest.as_deref().unwrap_or("live");
                    let short = &token[..token.len().min(16)];
                    preview_sources.insert(
                        id.clone(),
                        OtterCanvasPreviewSource::DataUrl(data_url.to_owned()),
                    );
                    (
                        true,
                        Some(format!(
                            "/v1/hook-bridge/canvas/nodes/{}/preview?v={short}",
                            encode_path_segment(&id)
                        )),
                    )
                } else {
                    (false, None)
                };
                nodes.push(OtterCanvasNode {
                    id,
                    component_id: String::new(),
                    workflow_node_id: String::new(),
                    upstream_workflow_node_ids: Vec::new(),
                    kind: OtterCanvasNodeKind::Screenshot,
                    label: kind_label.to_owned(),
                    art_id: None,
                    x: bounds.x,
                    y: bounds.y,
                    width: bounds.width,
                    height: bounds.height,
                    preview_available,
                    preview_url,
                    status: "ready".to_owned(),
                    error_message: None,
                    minified: false,
                    crop: None,
                    opacity: 1.0,
                    params: Value::Null,
                    result_candidates: Vec::new(),
                    selected_result_index: None,
                    group_id: None,
                    input_ports: Vec::new(),
                    output_ports: Vec::new(),
                });
            }
        }

        nodes.sort_by(|left, right| left.id.cmp(&right.id));
        apply_live_port_counts(
            &mut nodes,
            &window_port_counts,
            &window_to_node_id,
            &probe.live_links,
        );
        let mut edges = build_reconciled_live_edges(&nodes, base, probe, &window_to_node_id);
        sync_ports_and_edges(&mut nodes, &mut edges, None);
        let component_ids = component_ids_for(&nodes, &edges);
        let (workflow_node_ids, mut upstream_ids) = workflow_export_metadata_for(&nodes, &edges);
        for node in &mut nodes {
            node.component_id = component_ids
                .get(node.id.as_str())
                .cloned()
                .unwrap_or_else(|| node.id.clone());
            node.workflow_node_id = workflow_node_ids
                .get(node.id.as_str())
                .cloned()
                .unwrap_or_else(|| sanitize_workflow_node_id(&node.id));
            node.upstream_workflow_node_ids =
                upstream_ids.remove(node.id.as_str()).unwrap_or_default();
        }

        for node in &nodes {
            node.id.hash(&mut rev_hasher);
            node.x.to_bits().hash(&mut rev_hasher);
            node.y.to_bits().hash(&mut rev_hasher);
            node.width.to_bits().hash(&mut rev_hasher);
            node.height.to_bits().hash(&mut rev_hasher);
            node.preview_url.hash(&mut rev_hasher);
            node.status.hash(&mut rev_hasher);
            node.input_ports.len().hash(&mut rev_hasher);
            node.output_ports.len().hash(&mut rev_hasher);
        }
        for edge in &edges {
            edge.id.hash(&mut rev_hasher);
            edge.source_node_id.hash(&mut rev_hasher);
            edge.source_port_id.hash(&mut rev_hasher);
            edge.target_node_id.hash(&mut rev_hasher);
            edge.target_port_id.hash(&mut rev_hasher);
        }

        Some(Self {
            snapshot: OtterCanvasSnapshot {
                available: true,
                revision: format!("live-{:016x}", rev_hasher.finish()),
                updated_at: base.and_then(|doc| doc.snapshot.updated_at.clone()),
                workflow_id: None,
                bounds: canvas_bounds(&nodes),
                nodes,
                edges,
                warnings: Vec::new(),
            },
            groups,
            preview_sources,
            preview_roots,
            coordinate_space,
        })
    }
}
