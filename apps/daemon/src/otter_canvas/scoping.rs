// Target-scoped filtering, virtual-wall coordinate mapping, and projected sticker synthesis.

pub(crate) struct OtterCanvasTileMapping {
    pub source_rect: OtterCanvasBounds,
    pub target_rect: OtterCanvasBounds,
    pub document: std::sync::Arc<OtterCanvasDocument>,
}

pub(crate) struct ProjectedStickerInput {
    pub unit_id: String,
    pub width: u32,
    pub height: u32,
    pub revision: u64,
    pub image_base64: String,
}

fn parse_canvas_groups(root: &Value) -> Vec<OtterCanvasGroup> {
    let Some(items) = root.get("groups").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut groups = Vec::new();
    for item in items.iter().take(64) {
        let Some(id) = non_empty_string(item.get("id")) else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let name = non_empty_string(item.get("name")).unwrap_or_else(|| id.clone());
        let hidden = item.get("hidden").and_then(Value::as_bool).unwrap_or(false);
        groups.push(OtterCanvasGroup { id, name, hidden });
    }
    groups
}

fn rewrite_preview_url_with_target(
    preview_url: Option<&str>,
    target: Option<&str>,
) -> Option<String> {
    let url = preview_url?;
    let Some(target) = target.map(str::trim).filter(|value| !value.is_empty()) else {
        return Some(url.to_owned());
    };
    let encoded_target = encode_path_segment(target);
    if let Some((base, query)) = url.split_once('?') {
        Some(format!("{base}?target={encoded_target}&{query}"))
    } else {
        Some(format!("{url}?target={encoded_target}"))
    }
}

fn bounds_intersect(a: OtterCanvasBounds, b: OtterCanvasBounds) -> bool {
    a.width > 0.0
        && a.height > 0.0
        && b.width > 0.0
        && b.height > 0.0
        && a.x < b.x + b.width
        && b.x < a.x + a.width
        && a.y < b.y + b.height
        && b.y < a.y + a.height
}

fn rebuild_scoped_document(
    base: &OtterCanvasDocument,
    mut nodes: Vec<OtterCanvasNode>,
    target: Option<&str>,
    scope_tag: &str,
) -> OtterCanvasDocument {
    nodes.sort_by(|left, right| left.id.cmp(&right.id));
    let member_ids: HashSet<String> = nodes.iter().map(|node| node.id.clone()).collect();
    for node in &mut nodes {
        node.preview_url = rewrite_preview_url_with_target(node.preview_url.as_deref(), target);
    }
    let node_lookup: HashMap<&str, &OtterCanvasNode> =
        nodes.iter().map(|node| (node.id.as_str(), node)).collect();
    let mut edges = Vec::new();
    for edge in &base.snapshot.edges {
        let (Some(source_node), Some(target_node)) = (
            node_lookup.get(edge.source_node_id.as_str()),
            node_lookup.get(edge.target_node_id.as_str()),
        ) else {
            continue;
        };
        let (source_point, target_point) = edge_port_points(source_node, target_node);
        edges.push(OtterCanvasEdge {
            source_point,
            target_point,
            ..edge.clone()
        });
    }
    edges.sort_by(|left, right| left.id.cmp(&right.id));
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
        node.upstream_workflow_node_ids = upstream_ids.remove(node.id.as_str()).unwrap_or_default();
    }
    let preview_sources = base
        .preview_sources
        .iter()
        .filter(|(id, _)| member_ids.contains(*id))
        .map(|(id, source)| (id.clone(), source.clone()))
        .collect();
    let mut hasher = DefaultHasher::new();
    base.snapshot.revision.hash(&mut hasher);
    scope_tag.hash(&mut hasher);
    for node in &nodes {
        node.id.hash(&mut hasher);
    }
    OtterCanvasDocument {
        snapshot: OtterCanvasSnapshot {
            available: base.snapshot.available,
            revision: format!("{:016x}", hasher.finish()),
            updated_at: base.snapshot.updated_at.clone(),
            workflow_id: base.snapshot.workflow_id.clone(),
            bounds: canvas_bounds(&nodes),
            nodes,
            edges,
            warnings: base.snapshot.warnings.clone(),
        },
        groups: base.groups.clone(),
        preview_sources,
        preview_roots: base.preview_roots.clone(),
        coordinate_space: base.coordinate_space,
    }
}

impl OtterCanvasDocument {
    pub(crate) fn with_target_preview_urls(&self, target: Option<&str>) -> Self {
        let Some(target) = target.map(str::trim).filter(|value| !value.is_empty()) else {
            return self.clone();
        };
        rebuild_scoped_document(self, self.snapshot.nodes.clone(), Some(target), target)
    }

    pub(crate) fn scoped_to_group(&self, group_id: &str, target: Option<&str>) -> Self {
        let nodes = self
            .snapshot
            .nodes
            .iter()
            .filter(|node| node.group_id.as_deref() == Some(group_id))
            .cloned()
            .collect();
        rebuild_scoped_document(self, nodes, target, &format!("group:{group_id}"))
    }

    pub(crate) fn scoped_to_rect(&self, rect: OtterCanvasBounds, target: Option<&str>) -> Self {
        let logical_rect = self.physical_to_logical_bounds(rect);
        let nodes = self
            .snapshot
            .nodes
            .iter()
            .filter(|node| {
                bounds_intersect(
                    OtterCanvasBounds {
                        x: node.x,
                        y: node.y,
                        width: node.width,
                        height: node.height,
                    },
                    logical_rect,
                )
            })
            .cloned()
            .collect();
        let tag = format!(
            "rect:{:.1}:{:.1}:{:.1}:{:.1}",
            logical_rect.x, logical_rect.y, logical_rect.width, logical_rect.height
        );
        rebuild_scoped_document(self, nodes, target, &tag)
    }

    pub(crate) fn from_wall_tiles(tiles: &[OtterCanvasTileMapping], target: &str) -> Self {
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        let mut preview_sources = HashMap::new();
        let mut preview_roots = Vec::new();
        let mut seen_nodes = HashSet::new();
        let mut rev_hasher = DefaultHasher::new();
        target.hash(&mut rev_hasher);

        for (tile_idx, tile) in tiles.iter().enumerate() {
            if tile.source_rect.width <= 0.0
                || tile.source_rect.height <= 0.0
                || tile.target_rect.width <= 0.0
                || tile.target_rect.height <= 0.0
            {
                continue;
            }
            tile.document.snapshot.revision.hash(&mut rev_hasher);
            tile_idx.hash(&mut rev_hasher);
            for root in &tile.document.preview_roots {
                if !preview_roots.contains(root) {
                    preview_roots.push(root.clone());
                }
            }
            let scale_x = tile.target_rect.width / tile.source_rect.width;
            let scale_y = tile.target_rect.height / tile.source_rect.height;
            let mut tile_node_ids = HashSet::new();

            for node in &tile.document.snapshot.nodes {
                let node_rect = OtterCanvasBounds {
                    x: node.x,
                    y: node.y,
                    width: node.width,
                    height: node.height,
                };
                if !bounds_intersect(node_rect, tile.source_rect)
                    || !seen_nodes.insert(node.id.clone())
                {
                    continue;
                }
                tile_node_ids.insert(node.id.clone());
                let mut mapped = node.clone();
                mapped.x = tile.target_rect.x + (node.x - tile.source_rect.x) * scale_x;
                mapped.y = tile.target_rect.y + (node.y - tile.source_rect.y) * scale_y;
                mapped.width = (node.width * scale_x).max(MIN_NODE_SIZE);
                mapped.height = (node.height * scale_y).max(MIN_NODE_SIZE);
                mapped.preview_url =
                    rewrite_preview_url_with_target(node.preview_url.as_deref(), Some(target));
                if let Some(source) = tile.document.preview_sources.get(&node.id) {
                    preview_sources.insert(node.id.clone(), source.clone());
                }
                nodes.push(mapped);
            }
            for edge in &tile.document.snapshot.edges {
                if tile_node_ids.contains(&edge.source_node_id)
                    && tile_node_ids.contains(&edge.target_node_id)
                {
                    edges.push(edge.clone());
                }
            }
        }

        nodes.sort_by(|left, right| left.id.cmp(&right.id));
        let lookup: HashMap<&str, &OtterCanvasNode> =
            nodes.iter().map(|node| (node.id.as_str(), node)).collect();
        let mut rebuilt_edges = Vec::new();
        for edge in edges {
            if let (Some(src), Some(dst)) = (
                lookup.get(edge.source_node_id.as_str()),
                lookup.get(edge.target_node_id.as_str()),
            ) {
                let (source_point, target_point) = edge_port_points(src, dst);
                rebuilt_edges.push(OtterCanvasEdge {
                    source_point,
                    target_point,
                    ..edge
                });
            }
        }
        rebuilt_edges.sort_by(|left, right| left.id.cmp(&right.id));
        sync_ports_and_edges(&mut nodes, &mut rebuilt_edges, None);
        let component_ids = component_ids_for(&nodes, &rebuilt_edges);
        let (workflow_node_ids, mut upstream_ids) =
            workflow_export_metadata_for(&nodes, &rebuilt_edges);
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
        Self {
            snapshot: OtterCanvasSnapshot {
                available: true,
                revision: format!("{:016x}", rev_hasher.finish()),
                updated_at: None,
                workflow_id: None,
                bounds: canvas_bounds(&nodes),
                nodes,
                edges: rebuilt_edges,
                warnings: Vec::new(),
            },
            groups: Vec::new(),
            preview_sources,
            preview_roots,
            coordinate_space: OtterCoordinateSpace::default(),
        }
    }

    pub(crate) fn from_projected_items(
        items: &[ProjectedStickerInput],
        updated_at: Option<String>,
        available: bool,
        target: &str,
    ) -> Self {
        let mut nodes = Vec::new();
        let mut preview_sources = HashMap::new();
        let mut rev_hasher = DefaultHasher::new();
        target.hash(&mut rev_hasher);
        available.hash(&mut rev_hasher);
        let mut cursor_x = 0.0_f64;

        for item in items {
            item.unit_id.hash(&mut rev_hasher);
            item.revision.hash(&mut rev_hasher);
            let width = (item.width as f64).max(MIN_NODE_SIZE);
            let height = (item.height as f64).max(MIN_NODE_SIZE);
            let data_url = format!("data:image/png;base64,{}", item.image_base64.trim());
            let preview_ok = preview_data_url_is_within_limit(&data_url);
            let version = format!("proj-{}", item.revision);
            let base_url = format!(
                "/v1/hook-bridge/canvas/nodes/{}/preview?v={version}",
                encode_path_segment(&item.unit_id)
            );
            let preview_url = preview_ok
                .then(|| rewrite_preview_url_with_target(Some(&base_url), Some(target)))
                .flatten();
            if preview_ok {
                preview_sources.insert(
                    item.unit_id.clone(),
                    OtterCanvasPreviewSource::DataUrl(data_url.into()),
                );
            }
            nodes.push(OtterCanvasNode {
                id: item.unit_id.clone(),
                component_id: item.unit_id.clone(),
                workflow_node_id: sanitize_workflow_node_id(&item.unit_id),
                upstream_workflow_node_ids: Vec::new(),
                kind: OtterCanvasNodeKind::Screenshot,
                label: "Screenshot Node".to_owned(),
                art_id: None,
                x: cursor_x,
                y: 0.0,
                width,
                height,
                preview_available: preview_ok,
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
            cursor_x += width + 48.0;
        }
        nodes.sort_by(|left, right| left.id.cmp(&right.id));
        let mut edges = Vec::new();
        sync_ports_and_edges(&mut nodes, &mut edges, None);
        Self {
            snapshot: OtterCanvasSnapshot {
                available,
                revision: format!("{:016x}", rev_hasher.finish()),
                updated_at,
                workflow_id: None,
                bounds: canvas_bounds(&nodes),
                nodes,
                edges,
                warnings: Vec::new(),
            },
            groups: Vec::new(),
            preview_sources,
            preview_roots: Vec::new(),
            coordinate_space: OtterCoordinateSpace::default(),
        }
    }
}
