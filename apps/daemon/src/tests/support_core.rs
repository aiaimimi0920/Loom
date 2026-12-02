// Shared core synchronization, temporary directory, image, and HTTP helpers for daemon test slices.
use super::*;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba};
use std::fs;
use std::io::{BufRead, Cursor, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct TestEnvOverride(&'static str, Option<std::ffi::OsString>);

impl TestEnvOverride {
    // Callers hold ENV_LOCK until the override has been dropped.
    fn new(name: &'static str, value: Option<&std::ffi::OsStr>) -> Self {
        let previous = std::env::var_os(name);
        match value {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
        Self(name, previous)
    }

    fn canvas_session(path: &Path) -> Self {
        Self::new("LOOM_OTTER_SESSION_PATH", Some(path.as_os_str()))
    }
}

impl Drop for TestEnvOverride {
    fn drop(&mut self) {
        match self.1.take() {
            Some(value) => std::env::set_var(self.0, value),
            None => std::env::remove_var(self.0),
        }
    }
}

/// Recover the process-wide test serialization guard even after an earlier panic so one fault
/// does not cascade into unrelated env-locked failures.
fn lock_ignoring_poison(
    mutex: &'static std::sync::Mutex<()>,
) -> std::sync::MutexGuard<'static, ()> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn otter_art_request(request_id: &str, node_id: &str, generation: u64) -> OtterArtExecuteRequest {
    OtterArtExecuteRequest {
        protocol_version: loom_protocol::HOOK_PROTOCOL_VERSION.to_owned(),
        request_id: request_id.to_owned(),
        node_id: node_id.to_owned(),
        art_id: "neuro.official/art".to_owned(),
        generation,
        device_id: Some("device:local".to_owned()),
        output_transports: vec![OtterTransportMode::SharedMemory],
        inputs: BTreeMap::new(),
        parameters: BTreeMap::new(),
        disabled_parameters: Vec::new(),
        deadline_at_ms: None,
    }
}

const CONCURRENCY_GATE_TIMEOUT: Duration = Duration::from_secs(5);

fn wait_for_test_gate(gate: &Arc<(Mutex<bool>, Condvar)>, timeout: Duration) -> bool {
    let (gate_lock, gate_signal) = &**gate;
    let released = gate_lock.lock().expect("read test gate");
    let (released, _) = gate_signal
        .wait_timeout_while(released, timeout, |released| !*released)
        .expect("wait test gate");
    *released
}

fn release_test_gate(gate: &Arc<(Mutex<bool>, Condvar)>) {
    let (gate_lock, gate_signal) = &**gate;
    *gate_lock.lock().expect("release test gate") = true;
    gate_signal.notify_all();
}

struct ConcurrencyTestFixture {
    releases: Vec<Box<dyn Fn() + Send + Sync>>,
    shutdown_tx: Option<mpsc::Sender<()>>,
    clients: Vec<thread::JoinHandle<()>>,
    server: Option<thread::JoinHandle<Result<()>>>,
}

impl ConcurrencyTestFixture {
    fn new(shutdown_tx: mpsc::Sender<()>, server: thread::JoinHandle<Result<()>>) -> Self {
        Self {
            releases: Vec::new(),
            shutdown_tx: Some(shutdown_tx),
            clients: Vec::new(),
            server: Some(server),
        }
    }

    fn add_release_action<F>(&mut self, action: F)
    where
        F: Fn() + Send + Sync + 'static,
    {
        self.releases.push(Box::new(action));
    }

    fn add_release_gate(&mut self, gate: Arc<(Mutex<bool>, Condvar)>) {
        self.add_release_action(move || release_test_gate(&gate));
    }

    fn release_gates(&self) {
        for release in &self.releases {
            release();
        }
    }

    fn request_shutdown(&mut self) {
        if let Some(shutdown_tx) = self.shutdown_tx.take() {
            let _ = shutdown_tx.send(());
        }
    }

    fn spawn_client<T, F>(&mut self, task: F) -> mpsc::Receiver<T>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let (result_tx, result_rx) = mpsc::channel();
        self.clients.push(thread::spawn(move || {
            let _ = result_tx.send(task());
        }));
        result_rx
    }

    fn join_clients(&mut self) -> Result<()> {
        let mut client_panicked = false;
        for client in self.clients.drain(..) {
            if client.join().is_err() {
                client_panicked = true;
            }
        }
        if client_panicked {
            anyhow::bail!("Loom concurrency fixture client thread panicked");
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        self.release_gates();
        self.request_shutdown();
        let clients_result = self.join_clients();
        let Some(server) = self.server.take() else {
            return clients_result;
        };
        let server_result = server
            .join()
            .map_err(|_| anyhow::anyhow!("Loom concurrency fixture server thread panicked"))?;
        clients_result?;
        server_result
    }
}

impl Drop for ConcurrencyTestFixture {
    fn drop(&mut self) {
        self.release_gates();
        self.request_shutdown();
        for client in self.clients.drain(..) {
            let _ = client.join();
        }
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

fn unique_temp_dir(name: &str) -> PathBuf {
    static NEXT_TEMP_ID: AtomicUsize = AtomicUsize::new(1);
    let mut dir = std::env::temp_dir();
    dir.push(format!(
        "loom-daemon-contract-{}-{}-{}",
        name,
        std::process::id(),
        NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed),
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn remove_test_dir(path: &Path) {
    fn make_writable(path: &Path) -> std::io::Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        if loom_security::metadata_has_link_semantics(&metadata) {
            return Ok(());
        }
        let mut permissions = metadata.permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(permissions.mode() | 0o200);
        }
        #[cfg(not(unix))]
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions)?;
        if metadata.is_dir() {
            for entry in fs::read_dir(path)? {
                make_writable(&entry?.path())?;
            }
        }
        Ok(())
    }

    let mut last_error = None;
    for _ in 0..20 {
        match make_writable(path).and_then(|()| fs::remove_dir_all(path)) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                last_error = Some(error);
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
    panic!(
        "cleanup test directory `{}` failed: {}",
        path.display(),
        last_error.expect("cleanup error")
    );
}

fn read_otter_bridge_json(socket: &mut loom_local_channel::ClientSocket) -> serde_json::Value {
    let response = socket.read().expect("read websocket frame");
    let response = response.into_text().expect("text frame");
    serde_json::from_str(&response).expect("response json")
}

fn test_png_base64() -> String {
    format!("data:image/png;base64,{}", BASE64.encode(test_png_bytes()))
}

fn test_png_bytes() -> Vec<u8> {
    let image = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(1, 1, vec![10, 20, 30, 255])
        .expect("test png image");
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut png, ImageFormat::Png)
        .expect("encode test png");
    png.into_inner()
}

fn http_request(port: u16, method: &str, path: &str, body: Option<&str>) -> String {
    let token = test_bound_daemon_token(port).unwrap_or_else(|| TEST_DAEMON_AUTH_TOKEN.to_owned());
    http_request_with_bearer(port, method, path, body, &token)
}

fn http_request_without_auth(port: u16, method: &str, path: &str, body: Option<&str>) -> String {
    http_request_with_extra_headers(port, method, path, body, "")
}

fn http_request_with_bearer(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
    token: &str,
) -> String {
    http_request_with_extra_headers(
        port,
        method,
        path,
        body,
        &format!("Authorization: Bearer {token}\r\n"),
    )
}

fn http_request_with_extra_headers(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
    extra_headers: &str,
) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect daemon");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("set timeout");
    if let Some(body) = body {
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{body}",
            body.len()
        )
        .expect("write request");
    } else {
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{extra_headers}Connection: close\r\n\r\n"
        )
        .expect("write request");
    }

    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read response");
    response
}

fn http_request_with_declared_content_length(
    port: u16,
    method: &str,
    path: &str,
    content_length: usize,
    token: Option<&str>,
) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect daemon");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("set timeout");
    let authorization = token
        .map(|token| format!("Authorization: Bearer {token}\r\n"))
        .unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {content_length}\r\n{authorization}Connection: close\r\n\r\n",
    )
    .expect("write request");
    stream.shutdown(Shutdown::Write).expect("shutdown write");

    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read response");
    response
}

fn response_json_body(response: &str) -> serde_json::Value {
    let body = response.split_once("\r\n\r\n").expect("response body").1;
    serde_json::from_str(body).expect("json body")
}

fn restore_env(name: &str, value: Option<String>) {
    match value {
        Some(value) => std::env::set_var(name, value),
        None => std::env::remove_var(name),
    }
}

struct EditionTestDaemon {
    port: u16,
    shutdown: mpsc::Sender<()>,
    handle: Option<JoinHandle<Result<()>>>,
}

impl EditionTestDaemon {
    fn start(config: DaemonConfig) -> Self {
        let daemon = LoomDaemon::bind(config).expect("bind test daemon");
        let port = daemon.local_addr().expect("daemon local addr").port();
        let (shutdown, rx) = mpsc::channel();
        let handle = thread::spawn(move || daemon.serve_until(rx));
        Self {
            port,
            shutdown,
            handle: Some(handle),
        }
    }

    fn stop(mut self) {
        let _ = self.shutdown.send(());
        if let Some(handle) = self.handle.take() {
            handle
                .join()
                .expect("join test daemon")
                .expect("clean daemon shutdown");
        }
    }
}

fn raw_http_get(port: u16, target: &str, extra_headers: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect test daemon");
    let raw = format!("GET {target} HTTP/1.1\r\n{extra_headers}Connection: close\r\n\r\n");
    stream.write_all(raw.as_bytes()).expect("write request");
    let mut out = String::new();
    stream.read_to_string(&mut out).expect("read response");
    out
}
