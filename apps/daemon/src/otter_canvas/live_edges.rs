// Reconciles live WorkspaceChrome port strip counts and synthesizes live link edges.

fn apply_live_port_counts(
    nodes: &mut [OtterCanvasNode],
    window_port_counts: &HashMap<String, (Option<usize>, Option<usize>)>,
    window_to_node_id: &HashMap<u64, String>,
    live_links: &[LiveDesktopLinkObservation],
) {
    for node in nodes {
        let Some(&(in_count, out_count)) = window_port_counts.get(&node.id) else {
            continue;
        };
        if let Some(count) = in_count {
            let has_incoming_live = live_links
                .iter()
                .any(|link| window_to_node_id.get(&link.to_window_id) == Some(&node.id));
            if count == 0 && !has_incoming_live {
                node.params = serde_json::json!({"image": "__DISABLED__"});
            } else if count > 1 && node.input_ports.len() < count {
                for idx in 0..count {
                    let port_id = if idx == 0 {
                        "image".to_owned()
                    } else {
                        format!("input_{}", idx + 1)
                    };
                    if !node.input_ports.iter().any(|port| port.id == port_id) {
                        node.input_ports.push(OtterCanvasPort {
                            id: port_id.clone(),
                            label: port_id,
                            point: OtterCanvasPoint::default(),
                            connected: false,
                        });
                    }
                }
            }
        }
        if let Some(count) = out_count {
            if count > 1 && node.output_ports.len() < count {
                for idx in 0..count {
                    let port_id = if idx == 0 {
                        "output".to_owned()
                    } else {
                        format!("output_{}", idx + 1)
                    };
                    if !node.output_ports.iter().any(|port| port.id == port_id) {
                        node.output_ports.push(OtterCanvasPort {
                            id: port_id.clone(),
                            label: port_id,
                            point: OtterCanvasPoint::default(),
                            connected: false,
                        });
                    }
                }
            }
        }
    }
}

fn build_reconciled_live_edges(
    nodes: &[OtterCanvasNode],
    base: Option<&OtterCanvasDocument>,
    probe: &LiveDesktopProbeSnapshot,
    window_to_node_id: &HashMap<u64, String>,
) -> Vec<OtterCanvasEdge> {
    let lookup: HashMap<&str, &OtterCanvasNode> =
        nodes.iter().map(|node| (node.id.as_str(), node)).collect();
    let mut edges = Vec::new();
    let live_link_cleared = probe.link_layer_active == Some(false);

    if !live_link_cleared {
        if let Some(base_doc) = base {
            for edge in &base_doc.snapshot.edges {
                if let (Some(src), Some(dst)) = (
                    lookup.get(edge.source_node_id.as_str()),
                    lookup.get(edge.target_node_id.as_str()),
                ) {
                    let (source_point, target_point) = edge_port_points(src, dst);
                    edges.push(OtterCanvasEdge {
                        source_point,
                        target_point,
                        ..edge.clone()
                    });
                }
            }
        }
    }

    for live_link in &probe.live_links {
        let (Some(src_id), Some(dst_id)) = (
            window_to_node_id.get(&live_link.from_window_id),
            window_to_node_id.get(&live_link.to_window_id),
        ) else {
            continue;
        };
        let (Some(src), Some(dst)) = (lookup.get(src_id.as_str()), lookup.get(dst_id.as_str()))
        else {
            continue;
        };
        let source_port_id = src
            .output_ports
            .get(live_link.from_port_index)
            .map(|port| port.id.clone())
            .or_else(|| {
                Some(if live_link.from_port_index == 0 {
                    "output".to_owned()
                } else {
                    format!("output_{}", live_link.from_port_index + 1)
                })
            });
        let target_port_id = dst
            .input_ports
            .get(live_link.to_port_index)
            .map(|port| port.id.clone())
            .or_else(|| {
                Some(if live_link.to_port_index == 0 {
                    "image".to_owned()
                } else {
                    format!("input_{}", live_link.to_port_index + 1)
                })
            });
        let already_present = edges.iter().any(|existing| {
            existing.source_node_id == *src_id
                && existing.target_node_id == *dst_id
                && (existing.target_port_id == target_port_id
                    || (existing.target_port_id.is_none() && live_link.to_port_index == 0))
        });
        if already_present {
            continue;
        }
        let (source_point, target_point) = edge_port_points(src, dst);
        edges.push(OtterCanvasEdge {
            id: format!(
                "live-edge-{src_id}-{}-{dst_id}-{}",
                live_link.from_port_index, live_link.to_port_index
            ),
            source_node_id: src_id.clone(),
            source_port_id,
            source_point,
            target_node_id: dst_id.clone(),
            target_port_id,
            target_point,
        });
    }

    edges.sort_by(|left, right| left.id.cmp(&right.id));
    edges
}
