// Compatibility entry point for standalone operators; not shipped inside the four packages.
mod mcp;

fn main() {
    loom_framework_runtime_host::start(None, Some(mcp::prepare_payload));
}
