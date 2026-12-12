use super::*;
use crate::otter_sync::HistoryDocument;
use serde_json::json;
use std::{fs, time::Duration};

fn archive(n: usize) -> HistoryDocument {
    let rows = (0..n)
        .map(|i| {
            json!({
                "entryId": format!("entry-{i}"), "workflowId":"w", "name":"First",
                "archivedAtMs":1, "data":"body.a\n".repeat(48000), "tags":["x"]
            })
        })
        .collect::<Vec<_>>();
    serde_json::from_value(json!({"entries": rows})).unwrap()
}

#[test]
fn writer_seeds_only_metadata_and_rejects_an_external_edit_before_first_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut cached = None;
    let mut doc = archive(1);
    save_history(root, &doc, &mut cached).unwrap();
    let seed = cached.as_ref().unwrap();
    assert!(seed.verified_since.is_none());
    let old = Arc::clone(&seed.index);
    assert!(Arc::ptr_eq(
        &old,
        &read_queued(root, &mut cached, Instant::now()).unwrap()
    ));
    assert_eq!(
        serde_json::to_value(old.as_ref()).unwrap(),
        json!({"entries":[{
            "entryId":"entry-0","workflowId":"w","name":"First","sourceDeviceId":null,
            "archivedAtMs":1,"tags":["x"]
        }]})
    );
    save_history(root, &doc, &mut cached).unwrap();
    let path = history_path(root);
    let contents = fs::read_to_string(&path).unwrap().replace("First", "Other");
    fs::write(&path, contents).unwrap();
    let new = read_queued(root, &mut cached, Instant::now()).unwrap();
    assert_eq!(new.entries[0].name, "Other");
    assert_eq!(old.entries[0].name, "First");
    doc.entries[0].name = "X".repeat(1024 * 1024);
    save_history(root, &doc, &mut cached).unwrap();
    assert!(cached.is_none());
}

#[test]
fn only_already_queued_same_root_reads_share_a_successful_validation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut cached = None;
    save_history(root, &archive(1), &mut cached).unwrap();
    let old = read_queued(root, &mut cached, Instant::now()).unwrap();
    let cutoff = cached.as_ref().unwrap().verified_since.unwrap();
    let queued = cutoff - Duration::from_micros(1);
    fs::write(history_path(root), b"malformed").unwrap();
    for _ in 0..8 {
        assert!(Arc::ptr_eq(
            &old,
            &read_queued(root, &mut cached, queued).unwrap()
        ));
        assert_eq!(cached.as_ref().unwrap().verified_since, Some(cutoff));
    }
    assert!(read_queued(root, &mut cached, cutoff).is_err());
    assert!(read_queued(root, &mut cached, queued).is_err());
    save_history(root, &archive(1), &mut cached).unwrap();
    read_queued(root, &mut cached, Instant::now()).unwrap();
    assert!(read_queued(&root.join("other"), &mut cached, queued)
        .unwrap()
        .entries
        .is_empty());
    assert!(cached.is_none());
}

#[test]
#[ignore = "paired archive validation timing on the same local file"]
fn measure_history_index() {
    use sha2::{Digest as _, Sha256};
    struct Previous(File, Sha256);
    impl Read for Previous {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1.update(&buf[..n]);
            Ok(n)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = history_path(root);
    let mut cached = None;
    save_history(root, &archive(16), &mut cached).unwrap();
    let mut samples = [Vec::new(), Vec::new()];
    let expected = cached.as_ref().unwrap().digest;
    let bytes = cached.as_ref().unwrap().bytes;
    for _ in 0..3 {
        for mode in [0, 1, 1, 0] {
            let start = Instant::now();
            if mode == 0 {
                let mut prev = Previous(File::open(&path).unwrap(), Sha256::new());
                assert_eq!(prev.0.metadata().unwrap().len(), bytes);
                io::copy(&mut prev, &mut io::sink()).unwrap();
                assert_eq!(&prev.1.finalize()[..], expected.as_ref());
            } else {
                let index = read_queued(root, &mut cached, start).unwrap();
                assert_eq!(index.entries.len(), 16);
                assert_eq!(cached.as_ref().unwrap().digest.as_ref(), expected.as_ref());
            }
            samples[mode].push(start.elapsed().as_micros());
        }
    }
    for s in &mut samples {
        s.sort_unstable();
    }
    eprintln!(
        "archive bytes={bytes} previous_us={:?} current_us={:?}",
        samples[0], samples[1]
    );
}
