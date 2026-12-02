#[path = "../mcp.rs"]
mod mcp;

fn main() {
    loom_framework_runtime_host::start(Some("mcp"), Some(mcp::prepare_payload));
}
