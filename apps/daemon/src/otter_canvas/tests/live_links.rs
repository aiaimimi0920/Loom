// Verifies live WorkspaceChrome link synthesis and unlinking reconciliation before disk checkpoints.

#[test]
fn reconcile_synthesizes_live_chrome_links_for_uncheckpointed_desktop_stickers() {
    let raw = serde_json::json!({
        "documentSchemaVersion": 1,
        "documentRevision": 6433,
        "stickers": [{
            "id": "old-closed-sticker",
            "type": "sticker",
            "x": 1659.0,
            "y": 1228.0,
            "w": 701.0,
            "h": 638.0
        }],
        "links": []
    });
    let base = OtterCanvasDocument::from_serialized_root(
        Path::new("C:/OtterNative/workspace.json"),
        serde_json::to_vec(&raw).unwrap(),
        raw,
        None,
    );

    let probe = LiveDesktopProbeSnapshot {
        otter_running: true,
        visible_windows: vec![
            LiveDesktopWindowObservation {
                window_id: 0x501,
                kind: LiveDesktopWindowKind::Workspace,
                x: 120,
                y: 90,
                width: 600,
                height: 520,
                pixel_digest: Some("aaaa1111".to_owned()),
                preview_data_url: Some(TINY_PNG_DATA_URL.into()),
                input_port_count: Some(1),
                output_port_count: Some(1),
            },
            LiveDesktopWindowObservation {
                window_id: 0x502,
                kind: LiveDesktopWindowKind::Workspace,
                x: 920,
                y: 110,
                width: 600,
                height: 520,
                pixel_digest: Some("bbbb2222".to_owned()),
                preview_data_url: Some(TINY_PNG_DATA_URL.into()),
                input_port_count: Some(1),
                output_port_count: Some(1),
            },
        ],
        link_layer_active: Some(true),
        live_links: vec![LiveDesktopLinkObservation {
            from_window_id: 0x501,
            from_port_index: 0,
            to_window_id: 0x502,
            to_port_index: 0,
        }],
    };

    let reconciled = OtterCanvasDocument::reconcile_with_live_windows(Some(&base), &probe).unwrap();
    assert_eq!(reconciled.snapshot.nodes.len(), 2);
    assert_eq!(reconciled.snapshot.edges.len(), 1);

    let left = reconciled
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == "otter-live-501")
        .unwrap();
    let right = reconciled
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == "otter-live-502")
        .unwrap();
    assert_eq!(left.component_id, right.component_id);
    assert!(left.output_ports[0].connected);
    assert!(right.input_ports[0].connected);

    let edge = &reconciled.snapshot.edges[0];
    assert_eq!(edge.source_node_id, "otter-live-501");
    assert_eq!(edge.target_node_id, "otter-live-502");
    assert_eq!(edge.source_point, left.output_ports[0].point);
    assert_eq!(edge.target_point, right.input_ports[0].point);
}

#[test]
fn reconcile_clears_stale_persisted_edges_when_live_chrome_layer_reports_no_links() {
    let raw = serde_json::json!({
        "documentSchemaVersion": 1,
        "documentRevision": 6460,
        "stickers": [
            {"id": "pin-a", "type": "sticker", "x": 100.0, "y": 100.0, "w": 400.0, "h": 300.0},
            {"id": "pin-b", "type": "sticker", "x": 700.0, "y": 100.0, "w": 400.0, "h": 300.0}
        ],
        "links": [{
            "id": "stale-link",
            "fromUnitId": "pin-a",
            "fromPortId": "output",
            "toUnitId": "pin-b",
            "toPortId": "image"
        }]
    });
    let base = OtterCanvasDocument::from_serialized_root(
        Path::new("C:/OtterNative/workspace.json"),
        serde_json::to_vec(&raw).unwrap(),
        raw,
        None,
    );

    let probe = LiveDesktopProbeSnapshot {
        otter_running: true,
        visible_windows: vec![
            LiveDesktopWindowObservation {
                window_id: 0x601,
                x: 100,
                y: 100,
                width: 400,
                height: 300,
                ..Default::default()
            },
            LiveDesktopWindowObservation {
                window_id: 0x602,
                x: 700,
                y: 100,
                width: 400,
                height: 300,
                ..Default::default()
            },
        ],
        link_layer_active: Some(false),
        live_links: Vec::new(),
    };

    let reconciled = OtterCanvasDocument::reconcile_with_live_windows(Some(&base), &probe).unwrap();
    assert_eq!(base.snapshot.edges[0].id, "stale-link");
    assert!(reconciled.snapshot.edges.is_empty());
    let mut ids: Vec<_> = reconciled
        .snapshot
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, ["pin-a", "pin-b"]);
    assert!(reconciled.snapshot.nodes.iter().all(|node| node
        .input_ports
        .iter()
        .all(|p| !p.connected)
        && node.output_ports.iter().all(|p| !p.connected)));
}

#[test]
fn reconcile_supports_multi_port_live_strip_counts_and_secondary_port_links() {
    let probe = LiveDesktopProbeSnapshot {
        otter_running: true,
        visible_windows: vec![
            LiveDesktopWindowObservation {
                window_id: 0x701,
                x: 100,
                y: 100,
                width: 360,
                height: 280,
                input_port_count: Some(0),
                output_port_count: Some(2),
                ..Default::default()
            },
            LiveDesktopWindowObservation {
                window_id: 0x702,
                x: 680,
                y: 100,
                width: 360,
                height: 280,
                input_port_count: Some(2),
                output_port_count: Some(1),
                ..Default::default()
            },
        ],
        link_layer_active: Some(true),
        live_links: vec![LiveDesktopLinkObservation {
            from_window_id: 0x701,
            from_port_index: 1,
            to_window_id: 0x702,
            to_port_index: 1,
        }],
    };

    let reconciled = OtterCanvasDocument::reconcile_with_live_windows(None, &probe).unwrap();
    let src = reconciled
        .snapshot
        .nodes
        .iter()
        .find(|n| n.id == "otter-live-701")
        .unwrap();
    let dst = reconciled
        .snapshot
        .nodes
        .iter()
        .find(|n| n.id == "otter-live-702")
        .unwrap();
    assert!(src.input_ports.is_empty());
    assert_eq!(src.output_ports.len(), 2);
    assert!(src.output_ports[1].connected);
    assert_eq!(dst.input_ports.len(), 2);
    assert!(dst.input_ports[1].connected);
    assert_eq!(reconciled.snapshot.edges.len(), 1);
    assert_eq!(
        reconciled.snapshot.edges[0].source_point,
        src.output_ports[1].point
    );
    assert_eq!(
        reconciled.snapshot.edges[0].target_point,
        dst.input_ports[1].point
    );
}
