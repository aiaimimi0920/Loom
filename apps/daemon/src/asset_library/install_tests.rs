use super::*;

#[test]
fn cloud_install_large_application_keeps_verified_file_not_archive_bytes() {
    let dir = std::env::temp_dir().join(format!("loom-large-prepare-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("large.zip");
    let mut payload = vec![42u8; 9 * 1024 * 1024];
    fs::write(&path, &payload).unwrap();
    let input = Input {
        task_id: None,
        publication_id: "publication".into(),
        kind: "application".into(),
        sha256: format!("{:x}", Sha256::digest(&payload)),
    };
    let receipt = json!({"publicationId":input.publication_id, "kind":"application", "policy":"application-large-zip-format-v1", "size":payload.len(), "sha256":input.sha256,"path":path});
    let mut prepared = checked_package(&input, receipt.clone()).unwrap();
    assert!(prepared.bytes.is_empty());
    assert_eq!(
        prepared.archive.as_ref().unwrap().metadata().unwrap().len(),
        payload.len() as u64
    );
    let mut first = [0];
    prepared
        .archive
        .as_mut()
        .unwrap()
        .read_exact(&mut first)
        .unwrap();
    assert_eq!(first, [payload[0]]);
    #[cfg(windows)]
    assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
    drop(prepared);
    let mut legacy = receipt.clone();
    legacy["policy"] = json!("application-zip-format-v1");
    assert!(checked_package(&input, legacy).is_err());
    payload[0] ^= 1;
    fs::write(&path, &payload).unwrap();
    let changed = checked_package(&input, receipt)
        .err()
        .expect("same-size archive with a different digest was accepted");
    assert_eq!(
        (changed.status, changed.code),
        (409, "asset_library_install_file_changed")
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cloud_install_rejects_paths_unknown_fields_and_unsupported_selection() {
    let sha = "a".repeat(64);
    for extra in [
        json!({"path":"C:/private.zip"}),
        json!({"bundledCatalog":true}),
        json!({"approve":true}),
    ] {
        let mut input = json!({"publicationId":"id","kind":"art","sha256":sha});
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(parse_input(&input.to_string()).is_err());
    }
    for kind in ["framework", ""] {
        assert!(
            parse_input(&json!({"publicationId":"id","kind":kind,"sha256":sha}).to_string())
                .is_err()
        );
    }
    let mut request = json!({"publicationId":"id","kind":"art","sha256":sha}).to_string();
    request.extend(std::iter::repeat_n(' ', 4096 - request.len()));
    assert!(parse_input(&request).is_ok());
    request.push(' ');
    let over_budget = parse_input(&request)
        .err()
        .expect("reject over-budget JSON");
    assert_eq!(
        (over_budget.status, over_budget.code),
        (413, "asset_library_request_budget")
    );
    assert!(parse_input(
        &json!({"publicationId":"id","kind":"art","sha256":"A".repeat(64)}).to_string()
    )
    .is_err());
}

#[test]
fn cloud_install_rechecks_selected_identity_and_saved_bytes() {
    let dir = std::env::temp_dir().join(format!("loom-cloud-install-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("package.zip");
    let bytes = b"bounded fixture, not executed";
    fs::write(&path, bytes).unwrap();
    let input = Input {
        task_id: None,
        publication_id: "publication".into(),
        kind: "capability".into(),
        sha256: format!("{:x}", Sha256::digest(bytes)),
    };
    let receipt = json!({"publicationId":input.publication_id,"kind":input.kind,"sha256":input.sha256,"size":bytes.len(),"path":path,"policy":"loom-capability-zip-clamav-v1"});
    let prepared = checked_package(&input, receipt.clone()).unwrap();
    assert_eq!(prepared.bytes, bytes);
    let mut unscanned = receipt.clone();
    unscanned["policy"] = json!("loom-capability-zip-format-v1");
    assert_eq!(checked_package(&input, unscanned).unwrap().bytes, bytes);
    let mcp_input = parse_input(
        &json!({"publicationId":"publication", "kind":"mcp", "sha256":input.sha256}).to_string(),
    )
    .unwrap();
    let mut mcp_receipt = receipt.clone();
    mcp_receipt["kind"] = json!("mcp");
    mcp_receipt["policy"] = json!("loom-mcp-zip-format-v1");
    assert_eq!(
        checked_package(&mcp_input, mcp_receipt.clone())
            .unwrap()
            .bytes,
        bytes
    );
    for policy in ["mcp-zip-format-v1", "loom-mcp-zip-clamav-v1"] {
        mcp_receipt["policy"] = json!(policy);
        assert!(checked_package(&mcp_input, mcp_receipt.clone()).is_err());
    }
    for (key, value) in [
        ("kind", json!("art")),
        ("sha256", json!("b".repeat(64))),
        ("publicationId", json!("other")),
        ("policy", json!("capability-zip-clamav-v1")),
        ("policy", json!("capability-zip-format-v1")),
        ("policy", json!("loom-art-zip-format-v1")),
    ] {
        let mut changed = receipt.clone();
        changed[key] = value;
        assert!(checked_package(&input, changed).is_err());
    }
    let mut tampered = *bytes;
    tampered[0] ^= 1;
    fs::write(&path, tampered).unwrap();
    let changed = checked_package(&input, receipt.clone())
        .err()
        .expect("same-size package with a different digest was accepted");
    assert_eq!(
        (changed.status, changed.code),
        (409, "asset_library_install_file_changed")
    );
    fs::write(&path, [bytes.as_slice(), b"extra"].concat()).unwrap();
    assert!(checked_package(&input, receipt.clone()).is_err());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn cloud_install_small_package_budget_rejects_an_otherwise_valid_archive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("package.zip");
    let mut bytes = vec![42u8; 8 * 1024 * 1024];
    let mut input = Input {
        task_id: None,
        publication_id: "publication".into(),
        kind: "capability".into(),
        sha256: String::new(),
    };
    for allowed in [true, false] {
        fs::write(&path, &bytes).unwrap();
        input.sha256 = format!("{:x}", Sha256::digest(&bytes));
        let receipt = json!({
            "publicationId": input.publication_id, "kind": input.kind,
            "policy": "loom-capability-zip-format-v1", "size": bytes.len(),
            "path": path, "sha256": input.sha256,
        });
        let result = checked_package(&input, receipt);
        if allowed {
            assert_eq!(result.unwrap().bytes, bytes);
            bytes.push(42);
        } else {
            let failure = result
                .err()
                .expect("accepted a package above the byte budget");
            assert_eq!(
                (failure.status, failure.code),
                (409, "asset_library_install_file_changed")
            );
        }
    }
}
