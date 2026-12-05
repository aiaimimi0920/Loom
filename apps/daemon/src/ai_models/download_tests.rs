use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::*;

const BODY: &str = "GGUF model data";
const PREFIX: &str = "GGUF";
const TAG: &str = "\"version-1\"";
const DEADLINE: Duration = Duration::from_secs(8);

fn request(listener: &TcpListener) -> (TcpStream, String) {
    let deadline = Instant::now() + DEADLINE;
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "no HTTP request");
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("accepting fixture request: {error}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(DEADLINE)).unwrap();
    let mut input = BufReader::new(&mut stream);
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        assert_ne!(input.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            return (stream, headers.to_ascii_lowercase());
        }
        headers.push_str(&line);
    }
}

fn begin(downloads: &Downloads, root: &Path, listener: &TcpListener, hash: &str) -> String {
    downloads
        .start_asset(
            root,
            Asset {
                file: "fixture.gguf".into(),
                url: format!("http://{}/fixture.gguf", listener.local_addr().unwrap())
                    .parse()
                    .unwrap(),
                sha256: Some(hash.into()),
                size: Some(BODY.len() as u64),
                runtime: false,
            },
            |_| {
                reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .map_err(|_| transfer::Failure::Network)
            },
        )
        .unwrap();
    downloads.status().unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn wait(downloads: &Downloads, until: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let state = downloads.0.lock().unwrap();
        let job = state.latest.as_ref().unwrap();
        let value = json!(*job.progress.lock().unwrap());
        let terminal = matches!(
            value["state"].as_str(),
            Some("completed" | "cancelled" | "failed")
        );
        if until(&value) && (!terminal || job.worker.is_finished()) {
            return value;
        }
        drop(state);
        assert!(Instant::now() < deadline, "last download status: {value}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn interrupted(
    downloads: &Downloads,
    root: &Path,
    listener: &TcpListener,
    hash: &str,
    discard: bool,
) {
    let copy = listener.try_clone().unwrap();
    let (release, blocked) = mpsc::channel();
    let upstream = thread::spawn(move || {
        let (mut stream, headers) = request(&copy);
        assert!(!headers.contains("\r\nrange:"));
        write!(stream, "HTTP/1.1 200 OK\r\nETag: {TAG}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{PREFIX}", BODY.len()).unwrap();
        blocked.recv_timeout(DEADLINE).unwrap();
    });
    let id = begin(downloads, root, listener, hash);
    wait(downloads, |status| status["receivedBytes"] == PREFIX.len());
    downloads.cancel(&id, discard).unwrap();
    wait(downloads, |status| status["state"] == "cancelled");
    release.send(()).unwrap();
    upstream.join().unwrap();
}

#[test]
fn download_resumes_exact_range_and_commits_only_verified_gguf() {
    for (range_start, tag, hash_matches, expected) in [
        (4, TAG, true, None),
        (5, TAG, true, Some("invalid partial download range")),
        (
            4,
            "\"version-2\"",
            true,
            Some("download changed since the partial transfer"),
        ),
        (4, TAG, false, Some("SHA-256 verification failed")),
    ] {
        let root = tempfile::tempdir().unwrap();
        let downloads = Downloads::default();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let hash = format!(
            "{:x}",
            Sha256::digest(if hash_matches { BODY } else { "wrong" })
        );
        interrupted(&downloads, root.path(), &listener, &hash, false);
        let models = root.path().join("models");
        let part = models.join("fixture.gguf.part");
        assert_eq!(fs::read_to_string(&part).unwrap(), PREFIX);
        assert!(models.join("fixture.gguf.part.json").is_file());
        assert!(!models.join("fixture.gguf").exists());
        let copy = listener.try_clone().unwrap();
        let upstream = thread::spawn(move || {
            let (mut stream, headers) = request(&copy);
            assert!(headers.contains("\r\nrange: bytes=4-\r\n"));
            assert!(headers.contains(&format!("\r\nif-range: {TAG}\r\n")));
            let tail = &BODY[range_start..];
            write!(stream, "HTTP/1.1 206 Partial Content\r\nConnection: close\r\nETag: {tag}\r\nContent-Length: {}\r\nContent-Range: bytes {range_start}-{}/{}\r\n\r\n{tail}", tail.len(), BODY.len() - 1, BODY.len()).unwrap();
        });
        begin(&downloads, root.path(), &listener, &hash);
        let result = wait(&downloads, |status| {
            matches!(status["state"].as_str(), Some("completed" | "failed"))
        });
        upstream.join().unwrap();
        assert!(!part.exists());
        assert!(!models.join("fixture.gguf.part.json").exists());
        if let Some(message) = expected {
            assert_eq!(result["state"], "failed");
            assert_eq!(result["message"], message);
            assert!(files::list(root.path()).unwrap().is_empty());
        } else {
            assert_eq!(result["state"], "completed");
            assert_eq!(result["sha256"], hash);
            assert_eq!(
                fs::read_to_string(files::model_path(root.path(), "fixture.gguf").unwrap())
                    .unwrap(),
                BODY
            );
        }
    }
}

#[test]
fn download_discard_cleans_both_partial_files_without_publishing() {
    let root = tempfile::tempdir().unwrap();
    let downloads = Downloads::default();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    interrupted(&downloads, root.path(), &listener, &"0".repeat(64), true);
    assert_eq!(fs::read_dir(root.path().join("models")).unwrap().count(), 0);
}

#[test]
fn live_pause_and_resume_toggle_download_state_and_telemetry() {
    let root = tempfile::tempdir().unwrap();
    let downloads = Downloads::default();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let hash = format!("{:x}", Sha256::digest(BODY));
    let copy = listener.try_clone().unwrap();
    let (release_tail, wait_tail) = mpsc::channel();
    let upstream = thread::spawn(move || {
        let (mut stream, _) = request(&copy);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nETag: {TAG}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{PREFIX}",
            BODY.len()
        )
        .unwrap();
        stream.flush().unwrap();
        wait_tail.recv_timeout(DEADLINE).unwrap();
        stream.write_all(&BODY.as_bytes()[PREFIX.len()..]).unwrap();
    });

    let id = begin(&downloads, root.path(), &listener, &hash);
    let mid = wait(&downloads, |status| status["receivedBytes"] == PREFIX.len());
    assert!(mid["downloadEngine"].as_str().is_some());
    downloads.pause(&id, true).unwrap();
    let paused = downloads.status().unwrap();
    assert_eq!(paused["state"], "paused");
    assert_eq!(paused["speedBytesPerSec"], 0);

    release_tail.send(()).unwrap();
    downloads.pause(&id, false).unwrap();
    let done = wait(&downloads, |status| status["state"] == "completed");
    upstream.join().unwrap();
    assert_eq!(done["sha256"], hash);
}
