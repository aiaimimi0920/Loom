#[test]
fn wall_live_grant_tracks_visibility_revision_owner_and_presenter_lifetime() {
    let root = TestRoot::new();
    let store = WallStore::open(&root.0).unwrap();
    let mut layout = populate(&store);
    let lease = store.connect("endpoint-left", "computer-a").unwrap();
    let grant = |actor, lease_id, revision, source| store.authorize_live("endpoint-left", actor, lease_id, revision, source);
    assert!(grant("computer-a", &lease.lease_id, 3, "live-1").is_ok());
    assert!(grant("computer-b", &lease.lease_id, 3, "live-1").is_err());
    assert!(grant("computer-a", "wrong", 3, "live-1").is_err());
    assert!(grant("computer-a", &lease.lease_id, 2, "live-1").is_err());
    assert!(grant("computer-a", &lease.lease_id, 3, "other").is_err());
    layout.revision = 4;
    layout.placements[0].rect.x = 0.0;
    layout.placements[0].rect.width = 100.0;
    store.put_layout(3, layout.clone()).unwrap();
    assert!(grant("computer-a", &lease.lease_id, 3, "live-1").is_err());
    assert!(grant("computer-a", &lease.lease_id, 4, "live-1").is_err(), "edge contact does not grant media");
    layout.revision = 5;
    layout.placements[0].rect.x = -100.0;
    store.put_layout(4, layout).unwrap();
    assert!(grant("computer-a", &lease.lease_id, 5, "live-1").is_ok());
    store.disconnect("endpoint-left", "computer-a", &lease.lease_id).unwrap();
    let replacement = store.connect("endpoint-left", "computer-a").unwrap();
    assert!(grant("computer-a", &lease.lease_id, 5, "live-1").is_err());
    assert!(grant("computer-a", &replacement.lease_id, 5, "live-1").is_ok());
    store.lock().unwrap().leases.get_mut("endpoint-left").unwrap().deadline = Instant::now();
    assert!(grant("computer-a", &replacement.lease_id, 5, "live-1").is_err());
}

#[test]
fn wall_live_checks_all_and_only_the_presenters_slices() {
    use loom_protocol::wall::WallRect;

    let root = TestRoot::new();
    let store = WallStore::open(&root.0).unwrap();
    let mut layout = populate(&store);
    let left = &mut layout.tiles[0];
    left.rect.width = 50.0;
    let crop = WallRect { x: 0.0, y: 0.0, width: 0.5, height: 1.0 };
    left.crop = Some(crop);
    let mut second = left.clone();
    second.tile_id = "left-second".into();
    second.rect.x = -50.0;
    second.crop = Some(WallRect { x: 0.5, ..crop });
    layout.tiles.push(second);
    layout.placements[0].rect.x = -50.0;
    layout.placements[0].rect.width = 50.0;
    let own = store.connect("endpoint-left", "computer-a").unwrap();
    let other = store.connect("endpoint-right", "computer-b").unwrap();
    for revision in [4, 5] {
        layout.revision = revision;
        store.put_layout(revision - 1, layout.clone()).unwrap();
        store.authorize_live("endpoint-left", "computer-a", &own.lease_id, revision, "live-1")
            .expect("Live intersects the second physical slice");
        let denied = store.authorize_live("endpoint-right", "computer-b", &other.lease_id, revision, "live-1").unwrap_err();
        assert_eq!((denied.status, denied.code), (403, "wall_live_forbidden"));
        layout.tiles.reverse();
    }
}
