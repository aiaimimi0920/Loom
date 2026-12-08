//! Packaged JavaScript must not execute a tampered interpreter or silently drop a bundled one.
use super::*;
use crate::StdioMcpClient;
use std::time::Duration;

const SCRIPT: &str = "runtime/server.js";
const NODE: &str = if cfg!(windows) {
    "runtime/node/node.exe"
} else {
    "runtime/node/bin/node"
};
const MANIFEST: &str = r#"{
    "schemaVersion":1,"id":"fixture-node","name":"Fixture Node","version":"1.0.0",
    "publisher":{"id":"publisher.test","name":"Publisher"},
    "transport":"stdio","entry":{"command":"runtime/server.js"}
}"#;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let base = repo.canonicalize().unwrap().join(".tmp");
        fs::create_dir_all(&base).unwrap();
        Self(create_unique_directory(&base, "mcp-node-verify").unwrap())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_spawn_refuses_interpreter(config: &McpServerConfig) {
    let result = StdioMcpClient::spawn_with_timeout(config, Duration::from_secs(5));
    assert!(
        matches!(result, Err(crate::McpError::PackageIntegrity(reason))
        if reason.contains("invalid bundled Node runtime"))
    );
}

#[test]
fn packaged_node_rejects_replaced_or_missing_interpreter() {
    let scratch = Scratch::new();
    let bytes = package_bytes_with_files(&[
        (MCP_SERVER_PACKAGE_MANIFEST, MANIFEST.as_bytes()),
        (SCRIPT, b"// fixture"),
        (NODE, b"interpreter fixture"),
    ]);
    let config = install_server_package(&scratch.0, &bytes).unwrap();
    let node = config.package.as_ref().unwrap().package_dir.join(NODE);
    assert_eq!(verify_stdio_launch(&config).unwrap().as_ref(), Some(&node));

    fs::write(&node, b"replaced interpreter").unwrap();
    assert_spawn_refuses_interpreter(&config);
    fs::remove_file(&node).unwrap();
    assert_spawn_refuses_interpreter(&config);
}

#[test]
fn packaged_node_refuses_unrecorded_interpreter() {
    let scratch = Scratch::new();
    let bytes = package_bytes_with_entry(MANIFEST, SCRIPT, b"// fixture");
    let config = install_server_package(&scratch.0, &bytes).unwrap();
    assert_eq!(verify_stdio_launch(&config).unwrap(), None);
    let node = config.package.as_ref().unwrap().package_dir.join(NODE);
    fs::create_dir_all(node.parent().unwrap()).unwrap();
    fs::write(&node, b"added interpreter").unwrap();
    assert_spawn_refuses_interpreter(&config);
}

#[cfg(windows)]
#[test]
#[ignore = "requires locally built stock-api.zip via LOOM_STOCK_MCP_TEST_ZIP"]
fn stock_mcp_archive_initializes_under_long_windows_install_path() {
    use std::os::windows::ffi::OsStrExt;
    let archive = std::env::var_os("LOOM_STOCK_MCP_TEST_ZIP")
        .expect("set LOOM_STOCK_MCP_TEST_ZIP to the stock build's MCP ZIP");
    let scratch = Scratch::new();
    let mut root = scratch.0.join("Windows install with spaces");
    // Rust canonicalize adds the verbatim prefix while ordinary installed roots don't need it.
    let normal_root = root.to_str().unwrap().trim_start_matches(r"\\?\");
    root = PathBuf::from(normal_root);
    while root.as_os_str().encode_wide().count() < 220 {
        root.push("nested stock package path");
    }
    let config = install_server_package(&root, &fs::read(archive).unwrap()).unwrap();
    assert!(
        Path::new(&config.command).as_os_str().encode_wide().count() > 260,
        "regression fixture must exceed the legacy Windows path budget"
    );
    assert_eq!(
        verify_stdio_launch(&config).unwrap(),
        Some(config.package.as_ref().unwrap().package_dir.join(NODE))
    );
    let mut client = StdioMcpClient::spawn_with_timeout(&config, Duration::from_secs(10)).unwrap();
    let result = client.initialize().unwrap();
    assert_eq!(result["serverInfo"]["name"], "stock-api");
    let list = client.list_tools().unwrap();
    assert!(list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| tool["name"] == "get_stock"));
    client.close().unwrap();
}
