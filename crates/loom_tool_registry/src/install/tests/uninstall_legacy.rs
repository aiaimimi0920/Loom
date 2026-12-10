use super::*;
use crate::install::uninstall::LEGACY_ART_UNINSTALL_PREFIX;
use serde_json::json;
use std::fs;

const LEGACY_ID: &str = "hook-wf-hook-pipeline-9d0e59f2";

fn legacy_tool() -> ToolDefinition {
    serde_json::from_value(json!({
        "id": LEGACY_ID, "name": "颜色迁移-压缩", "description": "local workflow", "enabled": true,
        "execution": {"type": "workflow", "workflowId": "hook-pipeline-9d0e59f2"},
        "metadata": {
            "art": {"englishName": "color-transfer-compress"},
            "artPackage": {"qualifiedId": LEGACY_ID, "version": "0.1.4", "trustStatus": "unsigned"},
            "authoring": {"origin": "local", "frameworkId": "neuro.official/workflow"},
            "packageSecurity": {"version": "0.1.4"}
        }
    }))
    .unwrap()
}

fn legacy_tree(root: &Path) -> PathBuf {
    let flat = root.join("arts").join(LEGACY_ID);
    let version = "versions/0.1.4-23bd61f75d1c";
    fs::create_dir_all(flat.join(version)).unwrap();
    for folder in ["state", "cache", "outputs", "locks"] {
        fs::create_dir(flat.join(folder)).unwrap();
    }
    fs::write(
        flat.join("active.json"),
        json!({
            "active": {"path": version, "version": "0.1.4", "digest": "23bd61f75d1c", "lockfile": "unused"},
            "previous": null, "localAuthoring": true, "bundledCatalog": false
        })
        .to_string(),
    )
    .unwrap();
    flat
}

#[test]
fn legacy_art_uninstall_preserves_same_short_id_from_another_publisher() {
    let root = temp_root();
    let registry = ToolRegistry::new(root.join("tools"));
    let qualified = format!("publisher.test/{LEGACY_ID}");
    let modern_root = root.join("arts").join(&qualified);
    fs::create_dir_all(&modern_root).unwrap();
    let mut published = legacy_tool();
    published.metadata.as_mut().unwrap()["packageSecurity"]["publisher"] =
        json!({"id": "publisher.test"});
    registry.save_tool(published).unwrap();
    let flat = legacy_tree(&root);
    let mut legacy = legacy_tool();
    // Recorded paths are never used as deletion targets.
    legacy.metadata.as_mut().unwrap()["artPackage"]["dir"] = json!(modern_root);
    registry.save_tool(legacy).unwrap();

    uninstall_art_package(&root, LEGACY_ID, &registry).expect("uninstall legacy Art");
    assert!(!flat.exists());
    assert!(modern_root.is_dir());
    assert_eq!(registry.list_tools().unwrap()[0].qualified_id(), qualified);
    assert_eq!(registry.list_tools().unwrap().len(), 1);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn legacy_art_uninstall_refuses_a_mixed_tree_or_a_non_legacy_registry_entry() {
    let root = temp_root();
    let registry = ToolRegistry::new(root.join("tools"));
    let flat = legacy_tree(&root);
    let mut legacy = legacy_tool();
    registry.save_tool(legacy.clone()).unwrap();

    // "state" is both a normal flat directory and a valid publisher-scoped Art id.
    let nested_package = flat.join("state/versions");
    fs::create_dir(&nested_package).unwrap();
    let err = uninstall_art_package(&root, LEGACY_ID, &registry).unwrap_err();
    assert!(err.to_string().contains("exclusive local package layout"));
    assert!(registry.get_tool(LEGACY_ID).unwrap().is_some() && nested_package.is_dir());
    fs::remove_dir(&nested_package).unwrap();

    legacy.metadata.as_mut().unwrap()["packageSecurity"]["publisher"] = json!({});
    registry.save_tool(legacy).unwrap();
    let err = uninstall_art_package(&root, LEGACY_ID, &registry).unwrap_err();
    assert!(err.to_string().contains("publisher is required"));
    assert!(registry.get_tool(LEGACY_ID).unwrap().is_some() && flat.is_dir());
    fs::remove_dir_all(&root).unwrap();
}

#[cfg(any(unix, windows))]
#[test]
fn legacy_art_uninstall_rejects_a_link_as_the_flat_root() {
    let root = temp_root();
    let registry = ToolRegistry::new(root.join("tools"));
    let outside = legacy_tree(&root.join("other-instance"));
    let flat = root.join("arts").join(LEGACY_ID);
    fs::create_dir(flat.parent().unwrap()).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &flat).unwrap();
    #[cfg(windows)]
    if let Err(error) = std::os::windows::fs::symlink_dir(&outside, &flat) {
        if error.raw_os_error() != Some(1314) {
            panic!("create test directory link: {error}");
        }
        eprintln!("Windows directory symlinks unavailable; skipping link fixture");
        fs::remove_dir_all(&root).unwrap();
        return;
    }
    registry.save_tool(legacy_tool()).unwrap();

    let err = uninstall_art_package(&root, LEGACY_ID, &registry).unwrap_err();
    assert!(err.to_string().contains("not a plain directory"));
    assert!(registry.get_tool(LEGACY_ID).unwrap().is_some());
    assert!(outside.join("active.json").is_file());
    #[cfg(unix)]
    fs::remove_file(flat).unwrap();
    #[cfg(windows)]
    fs::remove_dir(flat).unwrap();
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn legacy_art_uninstall_tombstone_recovery_uses_exact_legacy_registry_identity() {
    let root = temp_root();
    let registry = ToolRegistry::new(root.join("tools"));
    let live = legacy_tree(&root);
    registry.save_tool(legacy_tool()).unwrap();
    let tombstone = uninstall_tombstone_path(&live, LEGACY_ART_UNINSTALL_PREFIX).unwrap();
    fs::rename(&live, &tombstone).unwrap();
    recover_art_uninstall_tombstones(&root).expect("restore uncommitted uninstall");
    assert!(live.is_dir() && !tombstone.exists());

    fs::rename(&live, &tombstone).unwrap();
    registry.delete_tool(LEGACY_ID).unwrap();
    let mut published = legacy_tool();
    published.metadata.as_mut().unwrap()["packageSecurity"]["publisher"] =
        json!({"id": "publisher.test"});
    registry.save_tool(published).unwrap();
    recover_art_uninstall_tombstones(&root).expect("finish committed uninstall");
    assert!(!live.exists() && !tombstone.exists());
    assert!(registry
        .get_tool(&format!("publisher.test/{LEGACY_ID}"))
        .unwrap()
        .is_some());
    fs::remove_dir_all(&root).unwrap();
}
