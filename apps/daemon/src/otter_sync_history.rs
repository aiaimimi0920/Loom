//! Read-only projections of the workflow archive. Never return workflow bodies
//! or retain all decoded bodies just to count or list the entries.
use super::{history_lock, history_path};
use anyhow::Result;
use serde::{de::Visitor, Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    fs::File,
    io::{self, BufReader, Read, Seek},
    path::{Path, PathBuf},
    sync::Arc,
};

// Keep at most one small metadata projection, never the serialized archive.
// Check the actual file, not just timestamps: imports can preserve both size and mtime.
pub(super) struct Cached {
    root: PathBuf,
    digest: [u8; 32],
    bytes: u64,
    modified: Option<std::time::SystemTime>,
    index: Arc<Index>,
}

struct CheckedReader {
    file: File,
    hash: Sha256,
}

impl Read for CheckedReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Index {
    #[serde(default)]
    entries: Vec<Summary>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    entry_id: String,
    workflow_id: String,
    name: String,
    source_device_id: Option<String>,
    // Keep the persisted struct's field order for serde's sequence form.
    #[serde(rename = "data", deserialize_with = "validate_body", skip_serializing)]
    _data: (),
    #[serde(default)]
    tags: Vec<String>,
    archived_at_ms: u64,
}

// Ignoring this field would accept a missing or non-string body. Accept the
// parser's borrowed scratch string without copying it into a second buffer.
fn validate_body<'de, D: Deserializer<'de>>(de: D) -> Result<(), D::Error> {
    struct Body;
    impl Visitor<'_> for Body {
        type Value = ();

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a workflow string")
        }

        fn visit_str<E>(self, _: &str) -> Result<(), E> {
            Ok(())
        }
    }
    de.deserialize_str(Body)
}

fn cacheable(index: &Index) -> bool {
    if index.entries.len() > super::MAX_HISTORY_ENTRIES {
        return false;
    }
    let mut bytes = 0;
    for row in &index.entries {
        bytes += row.entry_id.capacity()
            + row.workflow_id.capacity()
            + row.name.capacity()
            + row.source_device_id.as_ref().map_or(0, String::capacity)
            + row.tags.capacity() * std::mem::size_of::<String>()
            + row.tags.iter().map(String::capacity).sum::<usize>();
        if bytes > 1024 * 1024 {
            return false;
        }
    }
    true
}

fn read(root: &Path) -> Result<Arc<Index>> {
    // A Windows reader can prevent rename-over-existing even with shared
    // delete access. Close the handle before allowing a writer to replace it.
    let mut cached = history_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    read_projection(root, &mut cached)
}

fn read_projection(root: &Path, cached: &mut Option<Cached>) -> Result<Arc<Index>> {
    let file = match File::open(history_path(root)) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            *cached = None;
            return Ok(Arc::default());
        }
        Err(error) => return Err(error.into()),
    };
    let metadata = file.metadata()?;
    let bytes = metadata.len();
    // A changed timestamp can rule out a hit and save a speculative full
    // read. An unchanged or unavailable timestamp never proves a hit.
    let modified = metadata.modified().ok();
    let mut reader = CheckedReader {
        file,
        hash: Sha256::new(),
    };
    if let Some(hit) = cached
        .as_ref()
        .filter(|hit| hit.root == root && hit.bytes == bytes && hit.modified == modified)
    {
        io::copy(&mut reader, &mut io::sink())?;
        let digest: [u8; 32] = reader.hash.finalize_reset().into();
        if hit.digest == digest {
            return Ok(Arc::clone(&hit.index));
        }
        reader.file.rewind()?;
    }
    // Hash the same bytes serde consumed, even if a same-size edit required a rewind.
    let index: Arc<Index> = Arc::new(serde_json::from_reader(BufReader::with_capacity(
        64 * 1024,
        &mut reader,
    ))?);
    *cached = cacheable(&index).then(|| Cached {
        root: root.to_owned(),
        bytes,
        modified,
        digest: reader.hash.finalize().into(),
        index: Arc::clone(&index),
    });
    Ok(index)
}

pub(super) fn count(root: &Path) -> Result<usize> {
    Ok(read(root)?.entries.len())
}

pub(super) fn list(root: &Path) -> Result<(u16, String)> {
    let index = read(root)?;
    Ok((200, serde_json::to_string(index.as_ref())?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::otter_sync::{load_history, save_history, sync_summary};
    use serde_json::{json, Value};
    use std::fs;

    fn write(root: &Path, value: &Value) {
        let path = history_path(root);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
    }

    fn archive() -> Value {
        json!({"entries":[
            {"entryId":"one","workflowId":"w1","name":"First","archivedAtMs":1,
             "data":"body\n\"text\"".repeat(24000)},
            {"entryId":"two","workflowId":"w2","name":"Other","archivedAtMs":2,
             "data":"nodes: []","sourceDeviceId":"d","tags":["abc"]}
        ]})
    }

    #[test]
    fn list_matches_the_wire_contract_and_does_not_hold_a_reader_across_replace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(list(root).unwrap(), (200, r#"{"entries":[]}"#.to_owned()));
        write(root, &archive());
        let old = read(root).unwrap();
        assert_eq!(count(root).unwrap(), 2);
        let (status, body) = list(root).unwrap();
        assert_eq!(status, 200);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            json!({"entries":[
                {"entryId":"one","workflowId":"w1","name":"First","archivedAtMs":1,
                 "sourceDeviceId":null,"tags":[]},
                {"entryId":"two","workflowId":"w2","name":"Other","archivedAtMs":2,
                 "sourceDeviceId":"d","tags":["abc"]}
            ]})
        );
        {
            let _guard = history_lock().lock().unwrap();
            let mut doc = load_history(root).unwrap();
            doc.entries.remove(0);
            save_history(root, &doc).unwrap();
        }
        assert_eq!(old.entries.len(), 2);
        assert_eq!(sync_summary(root).archived_workflow_count, 1);
        assert_eq!(read(root).unwrap().entries[0].entry_id, "two");

        write(
            root,
            &json!({"entries":[["two","w2","Other","d","body",["abc"],2]]}),
        );
        let doc = load_history(root).unwrap();
        let second = read(root).unwrap();
        assert_eq!(second.entries[0].tags, doc.entries[0].tags);
        assert_eq!(
            second.entries[0].archived_at_ms,
            doc.entries[0].archived_at_ms
        );
    }

    #[test]
    fn identical_content_reuses_metadata_but_same_length_changes_and_other_roots_do_not() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let mut doc = archive();
        write(a.path(), &doc);
        let mut cached = None;
        let old = read_projection(a.path(), &mut cached).unwrap();
        assert!(Arc::ptr_eq(
            &old,
            &read_projection(a.path(), &mut cached).unwrap()
        ));
        doc["entries"][0]["name"] = json!("After");
        let stamp = fs::metadata(history_path(a.path()))
            .unwrap()
            .modified()
            .unwrap();
        write(a.path(), &doc);
        File::options()
            .write(true)
            .open(history_path(a.path()))
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        assert_eq!(
            fs::metadata(history_path(a.path()))
                .unwrap()
                .modified()
                .unwrap(),
            stamp
        );
        let changed = read_projection(a.path(), &mut cached).unwrap();
        assert_eq!(changed.entries[0].name, "After");
        write(b.path(), &doc);
        assert!(!Arc::ptr_eq(
            &changed,
            &read_projection(b.path(), &mut cached).unwrap()
        ));
        doc["entries"][0]["name"] = json!("X".repeat(1024 * 1024));
        write(a.path(), &doc);
        assert_eq!(
            read_projection(a.path(), &mut cached)
                .unwrap()
                .entries
                .len(),
            2
        );
        assert!(cached.is_none());
    }

    #[test]
    fn projection_rejects_malformed_bodies_without_returning_cached_success() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, &json!({}));
        assert_eq!(count(root).unwrap(), 0);
        let mut doc = archive();
        write(root, &doc);
        assert_eq!(count(root).unwrap(), 2);
        for invalid in [None, Some(Value::Null), Some(json!(7)), Some(json!({}))] {
            let entry = doc["entries"][0].as_object_mut().unwrap();
            entry.remove("data");
            if let Some(value) = invalid {
                entry.insert("data".into(), value);
            }
            write(root, &doc);
            assert!(load_history(root).is_err());
            assert!(list(root).is_err());
            assert_eq!(sync_summary(root).archived_workflow_count, 0);
        }
    }
}
