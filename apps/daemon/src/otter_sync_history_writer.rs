//! Seed the bounded metadata index from an atomic archive write. The next
//! independent read still checks the entire file against the emitted digest.
use super::{cacheable, history_path, Cached, Context, Index, Summary, SHA256};
use crate::otter_sync::{HistoryDocument, MAX_HISTORY_ENTRIES};
use anyhow::Result;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    path::Path,
    sync::Arc,
};
use uuid::Uuid;

struct CheckedWriter {
    file: File,
    hash: Context,
    bytes: u64,
}

impl Write for CheckedWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let n = self.file.write(data)?;
        self.hash.update(&data[..n]);
        self.bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn project(doc: &HistoryDocument) -> Option<Index> {
    if doc.entries.len() > MAX_HISTORY_ENTRIES {
        return None;
    }
    // Refuse oversized metadata before cloning even one untrusted string.
    let mut budget = 1024 * 1024usize;
    for row in &doc.entries {
        budget = budget.checked_sub(
            row.entry_id.len()
                + row.workflow_id.len()
                + row.name.len()
                + row.source_device_id.as_ref().map_or(0, String::len)
                + row.tags.len() * std::mem::size_of::<String>()
                + row.tags.iter().map(String::len).sum::<usize>(),
        )?;
    }
    let index = Index {
        entries: doc
            .entries
            .iter()
            .map(|row| Summary {
                entry_id: row.entry_id.clone(),
                workflow_id: row.workflow_id.clone(),
                name: row.name.clone(),
                source_device_id: row.source_device_id.clone(),
                _data: (),
                tags: row.tags.clone(),
                archived_at_ms: row.archived_at_ms,
            })
            .collect(),
    };
    cacheable(&index).then_some(index)
}

pub(in crate::otter_sync) fn save_history(
    root: &Path,
    doc: &HistoryDocument,
    cached: &mut Option<Cached>,
) -> Result<()> {
    let path = history_path(root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", Uuid::new_v4()));
    let file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| -> Result<()> {
        let mut writer = CheckedWriter {
            file,
            hash: Context::new(&SHA256),
            bytes: 0,
        };
        {
            let mut out = BufWriter::with_capacity(64 * 1024, &mut writer);
            serde_json::to_writer_pretty(&mut out, doc)?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
        writer.file.sync_all()?;
        drop(writer.file);
        fs::rename(&tmp, &path)?;
        // A successful replace retires the previous reader cohort. No timestamp
        // is trusted here, including one sampled from a possibly replaced path.
        *cached = project(doc).map(|index| Cached {
            root: root.to_owned(),
            bytes: writer.bytes,
            digest: writer.hash.finish(),
            modified: None,
            verified_since: None,
            index: Arc::new(index),
        });
        Ok(())
    })();
    if let Err(error) = result {
        // Only our create_new succeeded; never clean up the existing archive.
        if let Err(cleanup) = fs::remove_file(&tmp) {
            return Err(error.context(format!(
                "workflow history temporary cleanup failed: {cleanup}"
            )));
        }
        return Err(error);
    }
    Ok(())
}
