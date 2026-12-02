//! Bundled package paths, checksum validation, and intake contracts.

use super::*;

#[test]
fn packaged_framework_path_uses_release_catalog() {
    let desktop_exe = Path::new(r"C:\Release\Loom.exe");

    assert_eq!(
        packaged_framework_package_path(desktop_exe, "cloud_api"),
        PathBuf::from(r"C:\Release\packages\frameworks\cloud_api.zip")
    );
}

#[test]
fn packaged_framework_checksum_mismatch_is_rejected() {
    let root = unique_temp_dir("framework-checksum");
    let package_path = root.join("cloud_api.zip");
    fs::write(&package_path, b"framework-package").expect("write package");
    fs::write(
        package_path.with_extension("zip.sha256"),
        format!("{}  cloud_api.zip\n", "0".repeat(64)),
    )
    .expect("write checksum");

    let error = read_verified_framework_package("cloud_api", &package_path)
        .expect_err("mismatched checksum must fail");

    assert!(error.contains("SHA-256 mismatch"), "{error}");
    fs::remove_dir_all(root).expect("cleanup checksum fixture");
}

#[test]
fn verified_package_rejects_growth_and_oversized_checksum_inputs() {
    let root = unique_temp_dir("bounded-package");
    let package_path = root.join("bounded.zip");
    let package = fs::File::create(&package_path).expect("create sparse package");
    package.set_len(9).expect("grow sparse package");
    let error = read_verified_package("Test", "bounded", &package_path, 8)
        .expect_err("oversized package must fail before allocation");
    assert!(error.contains("exceeds the 8-byte limit"), "{error}");

    fs::write(&package_path, b"small").expect("replace package");
    fs::write(package_path.with_extension("zip.sha256"), vec![b'a'; 4097])
        .expect("write oversized checksum");
    let error = read_verified_package("Test", "bounded", &package_path, 8)
        .expect_err("oversized checksum must fail");
    assert!(error.contains("exceeds the 4096-byte limit"), "{error}");
    fs::remove_dir_all(root).expect("cleanup bounded package fixture");
}

#[test]
fn packaged_framework_install_rejects_path_traversal_id() {
    let error = install_packaged_framework_from_exe(
        "http://127.0.0.1:1",
        "../escape",
        Path::new(r"C:\Release\Loom.exe"),
    )
    .expect_err("traversal framework id must fail before package lookup");
    assert!(error.contains("Invalid framework ID"), "{error}");
}
