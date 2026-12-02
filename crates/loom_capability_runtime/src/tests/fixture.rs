//! Compiled framed-protocol fixture shared by runtime lifecycle tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn compile_fixture(root: &Path) -> PathBuf {
    let runtime = root.join("runtime");
    fs::create_dir_all(&runtime).expect("runtime directory");
    let executable = runtime.join(if cfg!(windows) {
        "fixture.exe"
    } else {
        "fixture"
    });
    compile_cached_fixture(FIXTURE_SOURCE, &executable);
    executable
}

fn fnv1a_64(seed: u64, chunks: &[&[u8]]) -> u64 {
    let mut hash = seed;
    for chunk in chunks {
        for &byte in *chunk {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x1000_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    hash
}

fn compile_cached_fixture(source_code: &str, executable: &Path) {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let rustc_str = rustc.to_string_lossy();
    let parts: &[&[u8]] = &[
        b"loom-capability-runtime-fixture-v1",
        std::env::consts::OS.as_bytes(),
        std::env::consts::ARCH.as_bytes(),
        rustc_str.as_bytes(),
        source_code.as_bytes(),
    ];
    let hi = fnv1a_64(0xcbf2_9ce4_8422_2325, parts);
    let lo = fnv1a_64(0x8422_2325_cbf2_9ce4, parts);
    let digest = format!("{hi:016x}{lo:016x}-{}", source_code.len());

    let cache_dir = std::env::temp_dir().join("loom-test-rustc-cache");
    fs::create_dir_all(&cache_dir).expect("create test rustc cache dir");
    let cache_meta = fs::symlink_metadata(&cache_dir).expect("inspect test rustc cache dir");
    assert!(
        !cache_meta.file_type().is_symlink(),
        "test rustc cache directory must not be a symlink"
    );

    let ext = if cfg!(windows) { ".exe" } else { "" };
    let cached_bin = cache_dir.join(format!("cap-runtime-{digest}{ext}"));
    if !cached_bin.is_file() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let stage = cache_dir.join(format!("build-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&stage).expect("create rustc stage dir");
        let stage_src = stage.join("fixture.rs");
        let stage_bin = stage.join(format!("fixture{ext}"));
        fs::write(&stage_src, source_code).expect("write fixture source");
        let status = Command::new(&rustc)
            .arg(&stage_src)
            .arg("-C")
            .arg("debuginfo=0")
            .arg("-o")
            .arg(&stage_bin)
            .status()
            .expect("run rustc");
        assert!(status.success(), "compile fixture runtime");
        if !cached_bin.is_file() {
            let _ = fs::rename(&stage_bin, &cached_bin);
        }
        let _ = fs::remove_dir_all(&stage);
    }

    let source_bin = if cached_bin.is_file() {
        cached_bin
    } else {
        panic!("cached capability fixture binary missing after compilation");
    };
    fs::copy(&source_bin, executable).expect("copy cached fixture binary");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut perms = fs::metadata(executable)
            .expect("fixture metadata")
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(executable, perms).expect("set fixture executable mode");
    }
}

pub(super) fn temp_root(name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "loom-capability-runtime-{name}-{}-{nonce}",
        std::process::id()
    ))
}

pub(super) fn cleanup(root: &Path) {
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(root.with_extension("state"));
}

const FIXTURE_SOURCE: &str = r###"
use std::fs::OpenOptions;
use std::io::{Read, Write};
fn field(input: &str, key: &str) -> String {
    let marker = format!("\"{}\":\"", key);
    let rest = &input[input.find(&marker).unwrap() + marker.len()..];
    rest[..rest.find('\"').unwrap()].to_owned()
}
fn append_pid(path: &str) {
    let mut file = OpenOptions::new().create(true).append(true).open(path).unwrap();
    writeln!(file, "{}", std::process::id()).unwrap();
    file.flush().unwrap();
}
fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode == "tree-child" || mode == "tree-leaf" {
        let pid_file = std::env::args().nth(2).unwrap();
        append_pid(&pid_file);
        if mode == "tree-child" {
            std::process::Command::new(std::env::current_exe().unwrap())
                .arg("tree-leaf")
                .arg(&pid_file)
                .spawn()
                .unwrap();
        }
        loop { std::thread::sleep(std::time::Duration::from_secs(30)); }
    }
    let mut input = std::io::stdin();
    let mut output = std::io::stdout();
    loop {
        let mut length = [0u8; 4];
        if input.read_exact(&mut length).is_err() { break; }
        let mut bytes = vec![0u8; u32::from_be_bytes(length) as usize];
        input.read_exact(&mut bytes).unwrap();
        let request = String::from_utf8(bytes).unwrap();
        let id = field(&request, "requestId");
        let method = field(&request, "method");
        if (mode == "slow-init" || mode == "cancel-init") && method == "initialize" {
            let trigger = std::path::PathBuf::from(std::env::args().nth(2).unwrap());
            if trigger.exists() {
                std::fs::write(trigger.with_extension("started"), b"ready").unwrap();
                std::thread::sleep(std::time::Duration::from_millis(if mode == "cancel-init" { 10000 } else { 1500 }));
            }
        }
        if mode == "cancel-init" && method == "command" {
            let trigger = std::path::PathBuf::from(std::env::args().nth(2).unwrap());
            std::fs::write(trigger.with_extension("command"), b"dispatched").unwrap();
        }
        if (mode == "tree" || mode == "crash-tree") && method == "command" {
            let pid_file = std::env::args().nth(2).unwrap();
            std::process::Command::new(std::env::current_exe().unwrap())
                .arg("tree-child")
                .arg(&pid_file)
                .spawn()
                .unwrap();
            for _ in 0..100 {
                let ready = std::fs::read_to_string(&pid_file)
                    .map(|value| value.lines().count() >= 2)
                    .unwrap_or(false);
                if ready { break; }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if mode == "crash-tree" { std::process::exit(19); }
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
        if mode.starts_with("progress") && method == "command" {
            let count = if mode == "progress-flood" { 1025 } else { 2 };
            for index in 0..count {
                let status = if index == 0 { "accepted" } else { "progress" };
                let payload = if mode == "progress-large" { format!("\"{}\"", "x".repeat(4097)) } else { format!("{{\"step\":{}}}", index) };
                let response = format!(
                    "{{\"type\":\"response\",\"protocol\":\"loom.capability.runtime.v1\",\"apiVersion\":\"1.0\",\"requestId\":\"{}\",\"status\":\"{}\",\"payload\":{}}}", id, status, payload
                );
                if output.write_all(&(response.len() as u32).to_be_bytes()).is_err() { return; }
                if output.write_all(response.as_bytes()).is_err() { return; }
                if output.flush().is_err() { return; }
            }
        }
        if (mode == "hang" || mode == "progress-hang") && method == "command" {
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
        let (status, payload, error) = if mode == "fail-secret" && method == "command" {
            ("failed", "null", r#","error":{"code":"runtime_fault","message":"token=fixture-secret","retryable":false}"#)
        } else if mode == "extra" && method == "initialize" {
            ("succeeded", r#"{"contributions":{"commands":[{"id":"publisher.example/fixture.extra","title":"Extra"}]}}"#, "")
        } else if mode == "mutate" && method == "initialize" {
            ("succeeded", r#"{"contributions":{"commands":[{"id":"publisher.example/fixture.run","title":"Mutated"}]}}"#, "")
        } else if mode == "notice" {
            ("succeeded", r#"{"output":{"ok":true},"effects":[{"type":"notice.show","payload":{"message":"ready"}}]}"#, "")
        } else if mode == "clipboard" {
            ("succeeded", r#"{"output":{"ok":true},"effects":[{"type":"clipboard.writeText","payload":{"text":"ready"}}]}"#, "")
        } else if mode == "external-url" {
            ("succeeded", r#"{"output":{"ok":true},"effects":[{"type":"external.openUrl","payload":{"url":"https://example.com/path"}}]}"#, "")
        } else if mode == "attachment-forged" {
            ("succeeded", r#"{"output":{"ok":true},"effects":[{"type":"attachment.upsert","payload":{"attachmentId":"publisher.example/fixture.result","typeId":"publisher.example/fixture.result.v1","schemaVersion":"1.0","priorRevision":0,"revision":1,"resourceRefs":[{"resourceId":"sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff","kind":"file","digest":"ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff","byteLength":1,"leaseId":"lease:forged"}]}}]}"#, "")
        } else if mode == "bad-output" {
            ("succeeded", r#"{"output":{"ok":"wrong"}}"#, "")
        } else { ("succeeded", r#"{"ok":true}"#, "") };
        let response = format!(
            "{{\"type\":\"response\",\"protocol\":\"loom.capability.runtime.v1\",\"apiVersion\":\"1.0\",\"requestId\":\"{}\",\"status\":\"{}\",\"payload\":{}{} }}",
            id, status, payload, error
        );
        output.write_all(&(response.len() as u32).to_be_bytes()).unwrap();
        output.write_all(response.as_bytes()).unwrap();
        output.flush().unwrap();
        if method == "deactivate" { break; }
    }
}
"###;
