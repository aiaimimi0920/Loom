use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
#[cfg(windows)]
const CTRL_BREAK_EVENT: u32 = 1;

#[cfg(windows)]
unsafe extern "system" {
    fn GenerateConsoleCtrlEvent(ctrl_event: u32, process_group_id: u32) -> i32;
}

fn daemon_fixture() -> (tempfile::TempDir, Command) {
    let root = tempfile::Builder::new()
        .prefix("loom-daemon-cli-contract-")
        .tempdir()
        .expect("create isolated daemon fixture");
    let mut command = Command::new(env!("CARGO_BIN_EXE_loom-daemon"));
    command
        .env("LOOM_DAEMON_HOST", "127.0.0.1")
        .env("LOOM_DAEMON_PORT", "0")
        .env(
            "LOOM_CAPABILITY_MANIFEST_DIR",
            root.path().join("capabilities"),
        )
        .env("LOOM_CONTROL_PLANE_ROOT", root.path().join("control-plane"))
        .env("LOOM_CONFIGURATION_ROOT", root.path().join("configuration"));
    for name in [
        "LOOM_DAEMON_TOKEN",
        "LOOM_RUN_STORE_PATH",
        "LOOM_DAEMON_WORKERS",
        "LOOM_DAEMON_QUEUE_CAPACITY",
        "LOOM_GATEWAY_BASE_URL",
        "LOOM_GATEWAY_MODEL",
        "LOOM_GATEWAY_TOKEN",
        "LOOM_GATEWAY_TIMEOUT_SECS",
    ] {
        command.env_remove(name);
    }
    (root, command)
}

fn wait_for_manifest(manifest_path: &Path) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if manifest_path.exists() {
            let raw = fs::read_to_string(manifest_path).expect("read manifest");
            return serde_json::from_str(&raw).expect("valid manifest json");
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for manifest {}",
            manifest_path.display()
        );
        thread::sleep(Duration::from_millis(50));
    }
}

fn http_json_get(base_url: &str, path: &str, bearer_token: &str) -> serde_json::Value {
    let authority = base_url
        .strip_prefix("http://")
        .expect("loopback HTTP base URL");
    let mut stream = TcpStream::connect(authority).expect("connect daemon status endpoint");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("set daemon status timeout");
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {authority}\r\nAuthorization: Bearer {bearer_token}\r\nConnection: close\r\n\r\n"
    )
    .expect("write daemon status request");

    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .expect("read daemon status response");
    assert!(
        response.starts_with("HTTP/1.1 200 OK"),
        "unexpected daemon status response: [omitted]"
    );
    let body = response.split_once("\r\n\r\n").expect("status body").1;
    serde_json::from_str(body).expect("valid status JSON")
}

fn wait_for_exit_or_stop(mut child: Child, timeout: Duration) -> (bool, Output) {
    let deadline = Instant::now() + timeout;
    let exited_before_deadline = loop {
        if child
            .try_wait()
            .expect("read daemon process status")
            .is_some()
        {
            break true;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            break false;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let output = child.wait_with_output().expect("collect daemon output");
    (exited_before_deadline, output)
}

struct ChildGuard {
    child: Option<Child>,
}

impl ChildGuard {
    fn new(child: Child) -> Self {
        Self { child: Some(child) }
    }

    fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

#[test]
fn daemon_binary_writes_local_capability_manifest_from_cli_arg() {
    let (root, mut command) = daemon_fixture();
    let manifest_dir = root.path().join("cli-manifest");
    let child = ChildGuard::new(
        command
            .arg("--manifest-dir")
            .arg(&manifest_dir)
            .spawn()
            .expect("spawn loom daemon"),
    );

    let manifest = wait_for_manifest(&manifest_dir.join("loom.json"));
    child.stop();

    assert!(!root.path().join("capabilities/loom.json").exists());
    assert_eq!(manifest["schemaVersion"], 1);
    assert_eq!(manifest["appId"], "loom");
    assert_eq!(manifest["displayName"], "Loom");
    assert_eq!(manifest["transport"]["type"], "http");
    assert_eq!(manifest["transport"]["auth"], "bearer");
    assert!(manifest["transport"]["authToken"]
        .as_str()
        .is_some_and(|token| !token.is_empty()));
    assert!(manifest["transport"]["baseUrl"]
        .as_str()
        .expect("base url")
        .starts_with("http://127.0.0.1:"));
    assert!(manifest["capabilities"]
        .as_array()
        .expect("capabilities")
        .contains(&serde_json::Value::String("ai.chat.v1".to_owned())));
}

#[test]
fn daemon_binary_writes_local_capability_manifest_from_env_var() {
    let (root, mut command) = daemon_fixture();
    let manifest_dir = root.path().join("capabilities");
    let child = ChildGuard::new(command.spawn().expect("spawn loom daemon"));

    let manifest = wait_for_manifest(&manifest_dir.join("loom.json"));
    child.stop();

    assert_eq!(manifest["appId"], "loom");
    assert_eq!(manifest["transport"]["auth"], "bearer");
    assert!(manifest["transport"]["authToken"]
        .as_str()
        .is_some_and(|token| !token.is_empty()));
    assert!(manifest["transport"]["baseUrl"]
        .as_str()
        .expect("base url")
        .starts_with("http://127.0.0.1:"));
}

#[test]
fn daemon_binary_exposes_ai_gateway_configuration_from_environment() {
    let (root, mut command) = daemon_fixture();
    let manifest_dir = root.path().join("capabilities");
    let gateway_url = "http://127.0.0.1:4200";
    let gateway_token = "test-gateway-config-token";
    let child = ChildGuard::new(
        command
            .env("LOOM_GATEWAY_MODEL", "test-model")
            .env("LOOM_GATEWAY_BASE_URL", gateway_url)
            .env("LOOM_GATEWAY_TOKEN", gateway_token)
            .env("LOOM_GATEWAY_TIMEOUT_SECS", "1")
            .spawn()
            .expect("spawn Gateway-configured Loom daemon"),
    );

    let manifest = wait_for_manifest(&manifest_dir.join("loom.json"));
    let transport = &manifest["transport"];
    let status = http_json_get(
        transport["baseUrl"].as_str().expect("daemon base URL"),
        "/v1/ai/status",
        transport["authToken"].as_str().expect("daemon bearer"),
    );
    child.stop();

    assert!(!status.to_string().contains(gateway_token));
    assert_eq!(status["mode"], "gateway");
    assert_eq!(status["configured"], true);
    assert_eq!(status["model"], "test-model");
    assert_eq!(status["base_url"], gateway_url);
    assert_eq!(status["timeout_seconds"], 1);
    assert_eq!(status["has_token"], true);
}

#[test]
fn daemon_binary_creates_sqlite_run_store_under_control_plane_root() {
    let (root, mut command) = daemon_fixture();
    let child = ChildGuard::new(command.spawn().expect("spawn daemon"));
    assert_sqlite_run_store(
        root.path(),
        &root.path().join("control-plane/runs/loom-runs.sqlite3"),
    );
    child.stop();
}

fn assert_sqlite_run_store(root: &Path, expected_path: &Path) {
    let manifest = wait_for_manifest(&root.join("capabilities/loom.json"));
    let transport = &manifest["transport"];
    let status = http_json_get(
        transport["baseUrl"].as_str().expect("daemon base URL"),
        "/status",
        transport["authToken"].as_str().expect("daemon bearer"),
    );
    assert_eq!(status["run_store"]["mode"], "sqlite");
    assert_eq!(status["run_store"]["persistent"], true);
    let mut header = [0; 16];
    fs::File::open(expected_path)
        .expect("expected SQLite run-store file")
        .read_exact(&mut header)
        .expect("read SQLite file header");
    assert_eq!(&header, b"SQLite format 3\0");
}

#[test]
fn daemon_binary_honors_run_store_path_override() {
    let (root, mut command) = daemon_fixture();
    let override_path = root.path().join("custom/evidence.sqlite3");
    let child = ChildGuard::new(
        command
            .env("LOOM_RUN_STORE_PATH", &override_path)
            .spawn()
            .expect("spawn daemon"),
    );

    assert_sqlite_run_store(root.path(), &override_path);
    child.stop();
    assert!(!root
        .path()
        .join("control-plane/runs/loom-runs.sqlite3")
        .exists());
}

#[test]
fn daemon_binary_uses_bounded_request_executor_by_default() {
    let (root, mut command) = daemon_fixture();
    let manifest_dir = root.path().join("capabilities");
    let child = ChildGuard::new(command.spawn().expect("spawn daemon"));

    let manifest = wait_for_manifest(&manifest_dir.join("loom.json"));
    let bearer_token = manifest["transport"]["authToken"]
        .as_str()
        .expect("manifest bearer token");
    let status = http_json_get(
        manifest["transport"]["baseUrl"].as_str().expect("base URL"),
        "/status",
        bearer_token,
    );
    child.stop();

    assert_eq!(status["requestExecutor"]["mode"], "bounded_workers");
    assert_eq!(status["requestExecutor"]["workers"], 4);
    assert_eq!(status["requestExecutor"]["queueCapacity"], 32);
}

#[cfg(windows)]
#[test]
fn daemon_binary_exits_cleanly_on_console_break() {
    let (root, mut command) = daemon_fixture();
    let manifest_dir = root.path().join("capabilities");
    let mut child = ChildGuard::new(
        command
            .creation_flags(CREATE_NEW_PROCESS_GROUP)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn console-break Loom daemon"),
    );

    let _manifest = wait_for_manifest(&manifest_dir.join("loom.json"));
    let signaled =
        unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.child.as_ref().unwrap().id()) };
    assert_ne!(signaled, 0, "send CTRL_BREAK_EVENT to Loom daemon");

    let (exited_before_deadline, output) =
        wait_for_exit_or_stop(child.child.take().unwrap(), Duration::from_secs(5));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        exited_before_deadline,
        "daemon did not exit after CTRL_BREAK_EVENT; stdout={stdout}; stderr={stderr}"
    );
    assert!(
        output.status.success(),
        "daemon did not exit cleanly after CTRL_BREAK_EVENT; stdout={stdout}; stderr={stderr}"
    );
}

#[test]
fn daemon_binary_rejects_invalid_request_executor_environment() {
    let cases = [
        ("LOOM_DAEMON_WORKERS", "0"),
        ("LOOM_DAEMON_WORKERS", "33"),
        ("LOOM_DAEMON_WORKERS", "bad"),
        ("LOOM_DAEMON_QUEUE_CAPACITY", "0"),
        ("LOOM_DAEMON_QUEUE_CAPACITY", "1025"),
        ("LOOM_DAEMON_QUEUE_CAPACITY", "bad"),
    ];
    let occupied_listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve loopback port");
    let occupied_port = occupied_listener
        .local_addr()
        .expect("reserved loopback address")
        .port()
        .to_string();

    for (name, value) in cases {
        let (root, mut command) = daemon_fixture();
        let manifest_path = root.path().join("capabilities/loom.json");
        let child = command
            .env("LOOM_DAEMON_PORT", &occupied_port)
            .env(name, value)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn invalid daemon configuration");

        let (exited_before_deadline, output) = wait_for_exit_or_stop(child, Duration::from_secs(2));
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let manifest_created = manifest_path.exists();

        assert!(
            exited_before_deadline,
            "{name}={value} started instead of rejecting configuration; stdout={stdout}; stderr={stderr}"
        );
        assert!(
            !output.status.success(),
            "{name}={value} exited successfully"
        );
        let expected = match (name, value) {
            (_, "bad") => format!("{name} must be an unsigned integer, got `{value}`"),
            ("LOOM_DAEMON_WORKERS", _) => format!("{name} must be between 1 and 32, got {value}"),
            _ => format!("{name} must be between 1 and 1024, got {value}"),
        };
        assert!(stderr.contains(&expected), "expected {expected}: {stderr}");
        assert!(
            !stderr.contains("bind loom daemon"),
            "{name}={value} attempted to bind before validation: {stderr}"
        );
        assert!(
            !stdout.contains("listening on"),
            "{name}={value} started a listener: {stdout}"
        );
        assert!(
            !manifest_created,
            "{name}={value} wrote a discovery manifest before failing"
        );
    }
}
