// Opt-in conditional responses for browser and native JSON clients. Only the
// immutable document's owner retains its contents; no previews are pinned here.
use super::otter_canvas::OtterCanvasDocument;
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use uuid::Uuid;

const UNCHANGED: &str = r#"{"unchanged":true}"#;
const MAX_STAMPS: usize = 16;
static STAMPS: Mutex<VecDeque<Stamp>> = Mutex::new(VecDeque::new());

struct Stamp {
    scope: [u8; 32],
    document: Weak<OtterCanvasDocument>,
    token: String,
}

pub(super) struct Poll<'a> {
    scope: [u8; 32],
    token: &'a str,
}

impl<'a> Poll<'a> {
    pub(super) fn new(root: &Path, target: Option<&str>, token: &'a str) -> Option<Self> {
        if token != "initial"
            && !(token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return None;
        }
        // A new daemon, control plane or selected target starts a distinct stream.
        static INSTANCE: OnceLock<Uuid> = OnceLock::new();
        let root = root.as_os_str().as_encoded_bytes();
        let scope = Sha256::new()
            .chain_update(INSTANCE.get_or_init(Uuid::new_v4).as_bytes())
            .chain_update(root.len().to_le_bytes())
            .chain_update(root)
            .chain_update(target.unwrap_or_default().as_bytes())
            .finalize()
            .into();
        Some(Self { scope, token })
    }

    pub(super) fn respond(&self, document: &Arc<OtterCanvasDocument>) -> Result<String> {
        self.respond_with(document, &STAMPS)
    }

    fn respond_with(
        &self,
        document: &Arc<OtterCanvasDocument>,
        stamps: &Mutex<VecDeque<Stamp>>,
    ) -> Result<String> {
        let weak = Arc::downgrade(document);
        if self.token != "initial"
            && lock(stamps)?.iter().any(|stamp| {
                stamp.scope == self.scope
                    && stamp.document.ptr_eq(&weak)
                    && stamp.token == self.token
            })
        {
            return Ok(UNCHANGED.to_owned());
        }

        // Revision alone misses layout and overlay metadata. Freshly composed
        // targets (e.g. walls) compare the actual JSON, outside the cache lock.
        let mut body = br#"{"snapshot":"#.to_vec();
        serde_json::to_writer(&mut body, &document.snapshot)?;
        let digest = Sha256::new()
            .chain_update(self.scope)
            .chain_update(&body)
            .finalize();
        let token = format!("{digest:x}");
        if Arc::strong_count(document) > 1 {
            let mut entries = lock(stamps)?;
            entries.retain(|entry| entry.document.strong_count() > 0 && entry.scope != self.scope);
            if entries.len() == MAX_STAMPS {
                entries.pop_front();
            }
            entries.push_back(Stamp {
                scope: self.scope,
                document: weak,
                token: token.clone(),
            });
        }
        if token == self.token {
            return Ok(UNCHANGED.to_owned());
        }
        write!(body, r#","canvasToken":"{token}"}}"#)?;
        Ok(String::from_utf8(body)?)
    }
}

fn lock(stamps: &Mutex<VecDeque<Stamp>>) -> Result<std::sync::MutexGuard<'_, VecDeque<Stamp>>> {
    stamps
        .lock()
        .map_err(|_| anyhow::anyhow!("Otter canvas poll stamp lock poisoned"))
}
