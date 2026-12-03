// Extracts Otter node input/output port metadata and aligns world-space port and edge anchors.

#[derive(Clone, Debug, Default)]
struct RawNodePortHints {
    visibility: HashMap<String, bool>,
    output_keys: Vec<String>,
}

fn sanitize_port_label(raw: &str) -> String {
    raw.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(64)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn push_unique_port_id(target: &mut Vec<String>, candidate: &str) {
    let trimmed = candidate.trim();
    if !trimmed.is_empty() && !target.iter().any(|existing| existing == trimmed) {
        target.push(trimmed.to_owned());
    }
}

fn extract_raw_node_port_hints(raw_node: &Value) -> RawNodePortHints {
    let mut visibility = HashMap::new();
    if let Some(vis_obj) = node_value(raw_node, "portVisibility").and_then(Value::as_object) {
        for (key, val) in vis_obj {
            if let Some(flag) = val.as_bool() {
                visibility.insert(key.clone(), flag);
            } else if let Some(nested) = val.as_object() {
                for (sub_key, sub_val) in nested {
                    if let Some(flag) = sub_val.as_bool() {
                        visibility.insert(sub_key.clone(), flag);
                    }
                }
            }
        }
    }
    let mut output_keys = Vec::new();
    if let Some(outputs) = node_value(raw_node, "outputs").and_then(Value::as_object) {
        for preferred in ["output", "output_image"] {
            if outputs.contains_key(preferred) {
                push_unique_port_id(&mut output_keys, preferred);
            }
        }
        let mut remaining: Vec<&String> = outputs.keys().collect();
        remaining.sort();
        for key in remaining {
            push_unique_port_id(&mut output_keys, key);
        }
    }
    RawNodePortHints {
        visibility,
        output_keys,
    }
}

fn port_anchor_y(node: &OtterCanvasNode, index: usize, count: usize) -> f64 {
    if count == 0 {
        return node.y + node.height / 2.0;
    }
    // Minified pins and compact <=80px nodes distribute ports across node height
    // (putting a single port at exact vertical center `y + height / 2`).
    if node.minified || node.height <= 80.0 {
        return node.y + node.height * ((2 * index + 1) as f64) / ((2 * count) as f64);
    }
    // Full-size desktop stickers and Art cards follow Otter's `top + 36 + 36 * rank`
    // port rail spacing, falling back to bounded even spacing when many ports exist.
    let last_offset = 36.0 + 36.0 * (count.saturating_sub(1) as f64);
    if last_offset <= node.height - 20.0 {
        node.y + 36.0 + 36.0 * (index as f64)
    } else if count == 1 {
        node.y + node.height / 2.0
    } else {
        let usable = (node.height - 40.0).max(12.0);
        node.y + 20.0 + usable * (index as f64) / ((count - 1) as f64)
    }
}

fn build_side_ports(
    node: &OtterCanvasNode,
    ids: &[String],
    connected_ids: &HashSet<String>,
    has_untyped_connection: bool,
    is_input: bool,
) -> Vec<OtterCanvasPort> {
    let gap = if node.minified {
        MINIFIED_EDGE_PORT_GAP
    } else {
        DEFAULT_EDGE_PORT_GAP
    };
    let x = if is_input {
        node.x - gap
    } else {
        node.x + node.width + gap
    };
    let count = ids.len();
    ids.iter()
        .enumerate()
        .map(|(idx, id)| {
            let connected = connected_ids.contains(id) || (idx == 0 && has_untyped_connection);
            let label = {
                let clean = sanitize_port_label(id);
                if clean.is_empty() {
                    id.clone()
                } else {
                    clean
                }
            };
            OtterCanvasPort {
                id: id.clone(),
                label,
                point: OtterCanvasPoint {
                    x,
                    y: port_anchor_y(node, idx, count),
                },
                connected,
            }
        })
        .collect()
}

fn derive_node_port_ids(
    node: &OtterCanvasNode,
    hints: Option<&RawNodePortHints>,
    incoming_ports: &[Option<String>],
    outgoing_ports: &[Option<String>],
) -> (Vec<String>, Vec<String>) {
    let is_visible = |port_id: &str, default_visible: bool| -> bool {
        hints
            .and_then(|item| item.visibility.get(port_id).copied())
            .unwrap_or(default_visible)
    };

    let mut inputs = Vec::new();
    let has_any_incoming = !incoming_ports.is_empty();
    match node.kind {
        OtterCanvasNodeKind::Screenshot => {
            let disabled = sticker_image_input_disabled(&node.params);
            let connected_image = incoming_ports
                .iter()
                .any(|port| matches!(port.as_deref(), None | Some("image")));
            if connected_image || (!disabled && is_visible("image", true)) {
                push_unique_port_id(&mut inputs, "image");
            }
            for port_id in incoming_ports.iter().flatten() {
                push_unique_port_id(&mut inputs, port_id);
            }
        }
        OtterCanvasNodeKind::Art => {
            for port_id in incoming_ports.iter().flatten() {
                push_unique_port_id(&mut inputs, port_id);
            }
            if inputs.is_empty() && (has_any_incoming || is_visible("image", true)) {
                push_unique_port_id(&mut inputs, "image");
            }
            if let Some(params) = node.params.as_object() {
                let mut param_keys: Vec<&String> = params.keys().collect();
                param_keys.sort();
                for key in param_keys {
                    let lower = key.to_ascii_lowercase();
                    let is_secret = lower.contains("key")
                        || lower.contains("token")
                        || lower.contains("secret")
                        || lower.contains("password");
                    if is_secret {
                        continue;
                    }
                    let is_image_like = DEFAULT_IMAGE_INPUTS.contains(&key.as_str());
                    let default_vis = is_image_like && inputs.is_empty();
                    if is_visible(key, default_vis) {
                        push_unique_port_id(&mut inputs, key);
                    }
                }
            }
        }
        OtterCanvasNodeKind::Unknown => {
            for port_id in incoming_ports.iter().flatten() {
                push_unique_port_id(&mut inputs, port_id);
            }
            if inputs.is_empty() && has_any_incoming {
                push_unique_port_id(&mut inputs, "input");
            }
        }
    }

    let mut outputs = Vec::new();
    let has_any_outgoing = !outgoing_ports.is_empty();
    if let Some(item) = hints {
        for key in &item.output_keys {
            if is_visible(key, true)
                || outgoing_ports
                    .iter()
                    .any(|port| port.as_deref() == Some(key.as_str()))
            {
                push_unique_port_id(&mut outputs, key);
            }
        }
    }
    for port_id in outgoing_ports.iter().flatten() {
        push_unique_port_id(&mut outputs, port_id);
    }
    if outputs.is_empty()
        && !matches!(node.kind, OtterCanvasNodeKind::Unknown)
        && (has_any_outgoing || is_visible("output", true))
    {
        push_unique_port_id(&mut outputs, "output");
    }

    (inputs, outputs)
}

fn sync_ports_and_edges(
    nodes: &mut [OtterCanvasNode],
    edges: &mut [OtterCanvasEdge],
    raw_hints: Option<&HashMap<String, RawNodePortHints>>,
) {
    let mut incoming_by_node: HashMap<String, Vec<Option<String>>> = HashMap::new();
    let mut outgoing_by_node: HashMap<String, Vec<Option<String>>> = HashMap::new();
    for edge in edges.iter() {
        outgoing_by_node
            .entry(edge.source_node_id.clone())
            .or_default()
            .push(edge.source_port_id.clone());
        incoming_by_node
            .entry(edge.target_node_id.clone())
            .or_default()
            .push(edge.target_port_id.clone());
    }

    for node in nodes.iter_mut() {
        let incoming = incoming_by_node
            .get(&node.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let outgoing = outgoing_by_node
            .get(&node.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let incoming_named: HashSet<String> =
            incoming.iter().filter_map(|item| item.clone()).collect();
        let outgoing_named: HashSet<String> =
            outgoing.iter().filter_map(|item| item.clone()).collect();
        let incoming_untyped = incoming.iter().any(Option::is_none);
        let outgoing_untyped = outgoing.iter().any(Option::is_none);

        let (input_ids, output_ids) = if let Some(hints_map) = raw_hints {
            derive_node_port_ids(node, hints_map.get(&node.id), incoming, outgoing)
        } else if !node.input_ports.is_empty() || !node.output_ports.is_empty() {
            let mut in_ids: Vec<String> =
                node.input_ports.iter().map(|port| port.id.clone()).collect();
            for port_id in incoming.iter().flatten() {
                push_unique_port_id(&mut in_ids, port_id);
            }
            if in_ids.is_empty() && !incoming.is_empty() {
                push_unique_port_id(&mut in_ids, "image");
            }
            let mut out_ids: Vec<String> =
                node.output_ports.iter().map(|port| port.id.clone()).collect();
            for port_id in outgoing.iter().flatten() {
                push_unique_port_id(&mut out_ids, port_id);
            }
            if out_ids.is_empty() && !outgoing.is_empty() {
                push_unique_port_id(&mut out_ids, "output");
            }
            (in_ids, out_ids)
        } else {
            derive_node_port_ids(node, None, incoming, outgoing)
        };

        node.input_ports =
            build_side_ports(node, &input_ids, &incoming_named, incoming_untyped, true);
        node.output_ports =
            build_side_ports(node, &output_ids, &outgoing_named, outgoing_untyped, false);
    }

    let lookup: HashMap<&str, &OtterCanvasNode> =
        nodes.iter().map(|node| (node.id.as_str(), node)).collect();
    for edge in edges.iter_mut() {
        let (Some(src), Some(dst)) = (
            lookup.get(edge.source_node_id.as_str()),
            lookup.get(edge.target_node_id.as_str()),
        ) else {
            continue;
        };
        let fallback = edge_port_points(src, dst);
        edge.source_point = edge
            .source_port_id
            .as_deref()
            .and_then(|id| src.output_ports.iter().find(|port| port.id == id))
            .or_else(|| src.output_ports.first())
            .map(|port| port.point)
            .unwrap_or(fallback.0);
        edge.target_point = edge
            .target_port_id
            .as_deref()
            .and_then(|id| dst.input_ports.iter().find(|port| port.id == id))
            .or_else(|| dst.input_ports.first())
            .map(|port| port.point)
            .unwrap_or(fallback.1);
    }
}
