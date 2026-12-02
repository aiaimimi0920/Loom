//! Desktop bootstrap, daemon ownership, command, cache, transport, and package internals.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use tauri::{Manager, WindowEvent};

mod account_login;
mod app;
mod binary_http;
mod commands;
mod config;
mod connection_profile;
mod daemon;
mod daemon_auth;
mod diagnostics;
mod file_io;
mod framework_bootstrap;
mod framework_packages;
mod http_response;
mod loom_cache;
mod otter_bridge_subscription;
mod otter_cache;
mod transport;
mod tray;
mod types;

pub use app::*;
pub use daemon::*;
pub use loom_cache::*;
pub use otter_cache::*;
pub use types::*;

use binary_http::*;
use config::*;
use connection_profile::*;
use daemon_auth::*;
#[cfg(test)]
use diagnostics::*;
use file_io::*;
use framework_bootstrap::*;
use framework_packages::*;
use http_response::*;
use transport::*;

#[cfg(test)]
mod tests;
