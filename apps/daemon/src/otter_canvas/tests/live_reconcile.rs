const TINY_PNG_DATA_URL: &str =
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

fn win_obs(
    window_id: u64,
    kind: LiveDesktopWindowKind,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    pixel_digest: Option<&str>,
    preview_data_url: Option<&str>,
) -> LiveDesktopWindowObservation {
    LiveDesktopWindowObservation {
        window_id,
        kind,
        x,
        y,
        width,
        height,
        pixel_digest: pixel_digest.map(str::to_owned),
        preview_data_url: preview_data_url.map(str::to_owned),
        ..Default::default()
    }
}

#[test]
fn reconcile_returns_none_when_otter_process_not_running() {
    let probe = LiveDesktopProbeSnapshot {
        otter_running: false,
        ..Default::default()
    };
    assert!(OtterCanvasDocument::reconcile_with_live_windows(None, &probe).is_none());
}

#[test]
fn reconcile_clears_stale_disk_stickers_when_live_desktop_is_empty() {
    let raw = serde_json::json!({
        "documentSchemaVersion": 1,
        "documentRevision": 6364,
        "stickers": [{
            "id": "stale-0a5ff126",
            "type": "sticker",
            "x": 1526.0,
            "y": 845.0,
            "w": 966.0,
            "h": 886.0
        }],
        "links": [],
        "groups": [{"id": "grp-1", "name": "Reference"}]
    });
    let base = OtterCanvasDocument::from_serialized_root(
        Path::new("C:/OtterNative/workspace.json"),
        serde_json::to_vec(&raw).unwrap(),
        raw,
        Some("1796142720000".to_owned()),
    );
    assert_eq!(base.snapshot.nodes.len(), 1);

    let empty_live = LiveDesktopProbeSnapshot {
        otter_running: true,
        ..Default::default()
    };
    let reconciled =
        OtterCanvasDocument::reconcile_with_live_windows(Some(&base), &empty_live).unwrap();
    assert!(reconciled.snapshot.available);
    assert!(reconciled.snapshot.nodes.is_empty());
    let without_checkpoint =
        OtterCanvasDocument::reconcile_with_live_windows(None, &empty_live).unwrap();
    assert_eq!(without_checkpoint.snapshot.revision, "live-empty");
    assert_ne!(
        reconciled.snapshot.revision,
        without_checkpoint.snapshot.revision
    );
    assert_eq!(reconciled.groups.len(), 1);
}

#[test]
fn reconcile_replaces_stale_sticker_with_new_live_desktop_pins_and_stable_revision() {
    let raw = serde_json::json!({
        "documentSchemaVersion": 1,
        "documentRevision": 6364,
        "stickers": [{
            "id": "stale-0a5ff126",
            "type": "sticker",
            "x": 1526.0,
            "y": 845.0,
            "w": 966.0,
            "h": 886.0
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
            win_obs(
                0x1002a,
                LiveDesktopWindowKind::Workspace,
                240,
                180,
                578,
                594,
                Some("abcdef01234567899999"),
                Some(TINY_PNG_DATA_URL),
            ),
            win_obs(
                0x1004c,
                LiveDesktopWindowKind::Live,
                920,
                260,
                558,
                381,
                Some("1122334455667788aaaa"),
                Some(TINY_PNG_DATA_URL),
            ),
            win_obs(
                0x1006e,
                LiveDesktopWindowKind::Tile,
                1600,
                260,
                320,
                240,
                None,
                None,
            ),
        ],
        ..Default::default()
    };

    let first = OtterCanvasDocument::reconcile_with_live_windows(Some(&base), &probe).unwrap();
    let second = OtterCanvasDocument::reconcile_with_live_windows(Some(&base), &probe).unwrap();
    assert_eq!(first.snapshot.revision, second.snapshot.revision);
    assert_eq!(first.snapshot.nodes.len(), 3);
    assert_eq!(first.snapshot.nodes[0].id, "otter-live-1002a");
    assert_eq!(first.snapshot.nodes[0].width, 578.0);
    assert_eq!(first.snapshot.nodes[0].height, 594.0);
    assert!(first.snapshot.nodes[0].preview_available);
    assert!(first.preview_source("otter-live-1002a").is_some());
    assert_eq!(first.snapshot.nodes[1].id, "otter-live-1004c");
    assert_eq!(first.snapshot.nodes[2].id, "otter-live-1006e");
    assert!(!first.snapshot.nodes[2].preview_available);
    assert!(!first
        .snapshot
        .nodes
        .iter()
        .any(|node| node.id == "stale-0a5ff126"));
}

#[test]
fn reconcile_preserves_matched_art_pipeline_and_coordinate_space_scaling() {
    let raw = serde_json::json!({
        "documentSchemaVersion": 1,
        "documentRevision": 12,
        "otterNativeCoordinateSpace": {
            "origin": [-1920, 0],
            "scale": 2.0,
            "version": 1
        },
        "stickers": [
            {
                "id": "src-pin",
                "type": "sticker",
                "x": 100.0,
                "y": 50.0,
                "w": 200.0,
                "h": 150.0
            },
            {
                "id": "art-upscale",
                "type": "art",
                "artId": "neuro.official/upscale",
                "x": 400.0,
                "y": 50.0,
                "w": 200.0,
                "h": 150.0,
                "params": {"scale": 2}
            }
        ],
        "links": [{
            "id": "lnk-1",
            "fromUnitId": "src-pin",
            "toUnitId": "art-upscale",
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
            win_obs(
                0xaa01,
                LiveDesktopWindowKind::Workspace,
                -1720,
                100,
                400,
                300,
                Some("feedfacecafebeef"),
                Some(TINY_PNG_DATA_URL),
            ),
            win_obs(
                0xaa02,
                LiveDesktopWindowKind::Workspace,
                -720,
                120,
                400,
                300,
                Some("deadbeef00112233"),
                Some(TINY_PNG_DATA_URL),
            ),
        ],
        ..Default::default()
    };

    let reconciled = OtterCanvasDocument::reconcile_with_live_windows(Some(&base), &probe).unwrap();
    assert_eq!(reconciled.snapshot.nodes.len(), 2);
    assert_eq!(reconciled.snapshot.edges.len(), 1);
    let art = reconciled
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == "art-upscale")
        .unwrap();
    assert_eq!(art.kind, OtterCanvasNodeKind::Art);
    assert_eq!(art.x, 600.0);
    assert_eq!(art.y, 60.0);
    assert_eq!(art.params, serde_json::json!({"scale": 2}));
}

#[test]
fn reconcile_keeps_upstream_linked_and_art_output_previews_over_stale_capture_or_base_src() {
    let sky_url =
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
    let skyscraper_url =
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";
    let art_result_url =
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    let raw = serde_json::json!({
        "documentSchemaVersion": 1,
        "documentRevision": 6408,
        "stickers": [
            {
                "id": "left-sky",
                "type": "sticker",
                "x": 100.0,
                "y": 100.0,
                "w": 636.0,
                "h": 481.0,
                "src": sky_url
            },
            {
                "id": "right-linked",
                "type": "sticker",
                "x": 900.0,
                "y": 100.0,
                "w": 609.0,
                "h": 549.0,
                "src": skyscraper_url,
                "imageEditState": {"sourceSize": {"w": 609, "h": 549}},
                "stickerEditPropagation": {"acceptUpstream": true, "locallyEdited": false}
            },
            {
                "id": "art-node",
                "type": "art",
                "artId": "neuro.official/stylize",
                "x": 1700.0,
                "y": 100.0,
                "w": 400.0,
                "h": 400.0,
                "src": skyscraper_url,
                "outputs": {"output": art_result_url}
            }
        ],
        "links": [{
            "id": "link-sky",
            "fromUnitId": "left-sky",
            "fromPortId": "output",
            "toUnitId": "right-linked",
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
            win_obs(
                0x201,
                LiveDesktopWindowKind::Workspace,
                100,
                100,
                636,
                481,
                Some("aaaa111122223333"),
                Some(sky_url),
            ),
            win_obs(
                0x202,
                LiveDesktopWindowKind::Workspace,
                900,
                100,
                609,
                549,
                Some("bbbb444455556666"),
                Some(skyscraper_url),
            ),
            win_obs(
                0x203,
                LiveDesktopWindowKind::Workspace,
                1700,
                100,
                400,
                400,
                Some("cccc777788889999"),
                Some(skyscraper_url),
            ),
        ],
        ..Default::default()
    };

    let reconciled = OtterCanvasDocument::reconcile_with_live_windows(Some(&base), &probe).unwrap();
    assert_eq!(
        reconciled.preview_source("right-linked"),
        Some(&OtterCanvasPreviewSource::DataUrl(sky_url.to_owned())),
    );
    assert_eq!(
        reconciled.preview_source("art-node"),
        Some(&OtterCanvasPreviewSource::DataUrl(
            art_result_url.to_owned()
        )),
    );
}

#[test]
fn reconcile_preserves_links_and_ports_when_equal_size_stickers_move_or_resize_in_place() {
    let raw = serde_json::json!({
        "documentSchemaVersion": 1,
        "documentRevision": 6450,
        "stickers": [
            {"id": "pin-left", "type": "sticker", "x": 100.0, "y": 120.0, "w": 500.0, "h": 400.0},
            {"id": "pin-mid", "type": "sticker", "x": 750.0, "y": 120.0, "w": 500.0, "h": 400.0},
            {"id": "pin-resized", "type": "sticker", "x": 1400.0, "y": 120.0, "w": 420.0, "h": 360.0}
        ],
        "links": [
            {"id": "lnk-equal", "fromUnitId": "pin-left", "fromPortId": "output", "toUnitId": "pin-mid", "toPortId": "image"},
            {"id": "lnk-resized", "fromUnitId": "pin-mid", "fromPortId": "output", "toUnitId": "pin-resized", "toPortId": "image"}
        ]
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
            win_obs(
                0x301,
                LiveDesktopWindowKind::Workspace,
                140,
                160,
                500,
                400,
                Some("1111aaaa"),
                Some(TINY_PNG_DATA_URL),
            ),
            win_obs(
                0x302,
                LiveDesktopWindowKind::Workspace,
                810,
                170,
                500,
                400,
                Some("2222bbbb"),
                Some(TINY_PNG_DATA_URL),
            ),
            win_obs(
                0x303,
                LiveDesktopWindowKind::Workspace,
                1402,
                122,
                500,
                400,
                Some("3333cccc"),
                Some(TINY_PNG_DATA_URL),
            ),
        ],
        ..Default::default()
    };

    let reconciled = OtterCanvasDocument::reconcile_with_live_windows(Some(&base), &probe).unwrap();
    assert_eq!(reconciled.snapshot.edges.len(), 2);

    let left = reconciled
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == "pin-left")
        .unwrap();
    let mid = reconciled
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == "pin-mid")
        .unwrap();
    assert_eq!(
        left.output_ports[0].point,
        OtterCanvasPoint { x: 646.0, y: 196.0 }
    );
    assert_eq!(
        mid.input_ports[0].point,
        OtterCanvasPoint { x: 804.0, y: 206.0 }
    );

    let edge = reconciled
        .snapshot
        .edges
        .iter()
        .find(|item| item.id == "lnk-equal")
        .unwrap();
    assert_eq!(edge.source_point, left.output_ports[0].point);
    assert_eq!(edge.target_point, mid.input_ports[0].point);
}

#[test]
fn extracts_port_visibility_and_multi_port_art_anchors() {
    let raw = serde_json::json!({
        "documentSchemaVersion": 1,
        "documentRevision": 20,
        "stickers": [
            {
                "id": "hidden-out",
                "type": "sticker",
                "x": 0.0,
                "y": 0.0,
                "w": 300.0,
                "h": 240.0,
                "portVisibility": {"output": false}
            },
            {
                "id": "multi-art",
                "type": "art",
                "artId": "neuro.official/blend",
                "x": 420.0,
                "y": 0.0,
                "w": 320.0,
                "h": 240.0,
                "params": {"prompt": "sky", "strength": 0.7, "apiKey": "secret"},
                "portVisibility": {"prompt": true, "strength": true, "apiKey": true},
                "outputs": {"output": TINY_PNG_DATA_URL, "mask": TINY_PNG_DATA_URL}
            }
        ],
        "links": []
    });
    let doc = OtterCanvasDocument::from_serialized_root(
        Path::new("C:/OtterNative/workspace.json"),
        serde_json::to_vec(&raw).unwrap(),
        raw,
        None,
    );
    let hidden = doc
        .snapshot
        .nodes
        .iter()
        .find(|n| n.id == "hidden-out")
        .unwrap();
    assert_eq!(hidden.input_ports.len(), 1);
    assert!(hidden.output_ports.is_empty());

    let art = doc
        .snapshot
        .nodes
        .iter()
        .find(|n| n.id == "multi-art")
        .unwrap();
    let in_ids: Vec<&str> = art.input_ports.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(in_ids, vec!["image", "prompt", "strength"]);
    assert_eq!(art.input_ports[0].point.y, 36.0);
    assert_eq!(art.input_ports[1].point.y, 72.0);
    assert_eq!(art.input_ports[2].point.y, 108.0);
    let out_ids: Vec<&str> = art.output_ports.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(out_ids, vec!["output", "mask"]);
}
