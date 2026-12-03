#[test]
fn committed_result_preserves_wire_bytes_state_and_rollback_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("instances.json");
    let mut store = SurfaceInstanceStore::new(&path).unwrap();
    let original = create(&mut store).descriptor;
    let id = &original.instance_id;
    let address = format!("sha256:{}", "b".repeat(64));
    let mixed = serde_json::json!({
        "empty": [{}, [], null],
        "escaped\"key": ["换行\n", "\\", false, -0.0, i64::MIN, u64::MAX],
        "nested": [{&address: {"v": 1.25}}, {"different": true}]
    });
    let mut expected: SurfaceResultCommit = serde_json::from_value(serde_json::json!({
        "instanceId": id, "generation": 0, "requestId": "request:payload", "resultRevision": 1,
        "outputs": {
            "data": {"kind": "value", "value": mixed},
            "image": {"kind": "resource", "resource": {
                "resourceId": address, "kind": "image", "mime": "image/png", "size": 42}},
            "feed": {"kind": "stream", "stream": {"streamId": "feed", "itemType": "number"}}
        },
        "statePatch": {"shared": mixed}
    }))
    .unwrap();
    let check = |record: &SurfaceInstanceRecord, wire: &SurfaceResultCommit| {
        let held = record.latest_result.as_ref().unwrap();
        assert_eq!(
            serde_json::to_vec(held).unwrap(),
            serde_json::to_vec(wire).unwrap()
        );
        assert_eq!(
            serde_json::to_vec_pretty(held).unwrap(),
            serde_json::to_vec_pretty(wire).unwrap()
        );
        assert_eq!(
            record.authoritative_state.get_value().unwrap()["shared"],
            mixed
        );
    };
    // The merge is in place, but the outer transaction must still undo it on I/O failure.
    let before = store.get(id).unwrap();
    let bytes = fs::read(&path).unwrap();
    store.path = path.join("not-a-directory");
    assert!(matches!(
        store.commit_result(id, expected.clone()),
        Err(SurfaceStoreError::Io(_))
    ));
    assert_eq!(store.get(id).unwrap(), before);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    store.path = path.clone();
    check(
        &store.commit_result(id, expected.clone()).unwrap(),
        &expected,
    );
    let next = store
        .migrate_instance(id, Some(0), "2.0.0", &"c".repeat(64), 2, Value::Null)
        .unwrap();
    assert!(next.latest_result.is_none());
    drop(store);
    let mut store = SurfaceInstanceStore::new(&path).unwrap();
    let restored = store
        .migrate_instance(
            id,
            Some(1),
            &original.art_version,
            &original.package_digest,
            original.state_schema_version,
            Value::Null,
        )
        .unwrap();
    expected.generation = 2;
    check(&restored, &expected);
    drop(store);
    let reloaded = SurfaceInstanceStore::new(&path).unwrap();
    check(&reloaded.get(id).unwrap(), &expected);
}

#[test]
fn borrowed_full_list_includes_temporary_and_persistent_rows_in_store_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SurfaceInstanceStore::new(dir.path().join("instances.json")).unwrap();
    create(&mut store);
    store
        .create(
            "fixture/temporary",
            "2.0.0",
            &"c".repeat(64),
            1,
            SurfaceInstancePersistence::Temporary,
            SurfaceInstanceMode::Independent,
        )
        .unwrap();
    let old = serde_json::json!({"instances": store.list()});
    let (status, response) = crate::list_surface_instances(&Arc::new(Mutex::new(store))).unwrap();
    assert_eq!(status, 200);
    assert_eq!(serde_json::from_str::<Value>(&response).unwrap(), old);
}
