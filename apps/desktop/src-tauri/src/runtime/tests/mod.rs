//! Desktop host contract tests grouped by lifecycle and domain boundary.

use super::*;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(super) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
#[ignore = "child fixture launched by desktop daemon lifecycle tests"]
fn owned_daemon_sleep_fixture() {
    assert_eq!(
        std::env::var("LOOM_DESKTOP_OWNED_DAEMON_FIXTURE").as_deref(),
        Ok("1")
    );
    println!("OWNED_DAEMON_READY");
    std::io::stdout().flush().expect("flush fixture readiness");
    std::thread::sleep(Duration::from_secs(30));
}

mod cloud_timeout;
mod commands_cache;
mod fixtures;
mod lifecycle;
mod transport_paths;

use fixtures::*;
