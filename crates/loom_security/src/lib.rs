//! Security primitives shared by every Loom crate that handles untrusted input.
//!
//! This crate deliberately sits at the bottom of the dependency graph. `loom_mcp` and
//! `loom_tool_registry` both need the same archive extractor, the same outbound network
//! policy, and the same depth limit for untrusted JSON, but `loom_tool_registry` already
//! depends on `loom_mcp`, so neither can host the shared code. Keeping these primitives in
//! one leaf crate is what allows both sides of that edge to enforce identical rules.
//!
//! Nothing here may depend on another `loom_*` crate.

pub mod archive;
mod filesystem;
pub mod json;
pub mod network;
mod network_dns;
mod network_proxy;
mod network_proxy_relay;
mod network_proxy_request;
mod network_proxy_tunnel;

pub use filesystem::metadata_has_link_semantics;

/// Fill a fixed-size nonce or key seed from the operating system CSPRNG.
pub fn os_random_bytes<const N: usize>() -> [u8; N] {
    use rand_core::{OsRng, RngCore as _};
    let mut bytes = [0; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}
