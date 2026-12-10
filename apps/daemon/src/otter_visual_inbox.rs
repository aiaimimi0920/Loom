//! Daemon-local, volatile visual inbox; a burn lease transfers ownership on one locked read.
use super::otter_visual_wire::{self as wire, Admitted, PREFIX};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Instant,
};
use uuid::Uuid;

const MAX_ENTRIES: usize = 32;
const MAX_BYTES: usize = 128 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Inbox {
    entries: Mutex<Entries>,
    // Decoding/validation has its own admission slot; it never owns the inbox lock.
    admission: Mutex<()>,
}
#[derive(Default)]
struct Entries {
    queue: VecDeque<Entry>,
    bytes: usize,
}
struct Entry {
    id: String,
    value: Arc<Admitted>,
    until: Instant,
}

impl Entries {
    fn prune(&mut self, now: Instant) {
        self.queue.retain(|entry| {
            if now >= entry.until {
                self.bytes = self.bytes.saturating_sub(entry.value.bytes());
                false
            } else {
                true
            }
        });
    }
    fn insert(&mut self, entry: Entry) -> bool {
        let bytes = entry.value.bytes();
        if bytes > MAX_BYTES {
            return false;
        }
        while self.queue.len() >= MAX_ENTRIES || self.bytes.saturating_add(bytes) > MAX_BYTES {
            let Some(evicted) = self.queue.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(evicted.value.bytes());
        }
        self.bytes = self.bytes.saturating_add(bytes);
        self.queue.push_back(entry);
        true
    }
    fn read(&mut self, id: &str) -> Option<Arc<Admitted>> {
        let index = self.queue.iter().position(|entry| entry.id == id)?;
        if self.queue[index].value.burn {
            let entry = self.queue.remove(index).expect("selected entry");
            self.bytes = self.bytes.saturating_sub(entry.value.bytes());
            Some(entry.value)
        } else {
            Some(self.queue[index].value.clone())
        }
    }
}

impl Inbox {
    pub fn prune(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.prune(Instant::now());
        }
    }

    pub fn accept(&self, body: &str, loom_id: &str) -> Result<Value, (u16, &'static str)> {
        let _guard = self
            .admission
            .try_lock()
            .map_err(|_| (503, "visual_context_busy"))?;
        let value = wire::parse(body).ok_or((400, "invalid_visual_context"))?;
        let id = Uuid::new_v4().simple().to_string();
        let until = Instant::now() + value.expiration;
        let expires = crate::unix_time_millis().saturating_add(value.expiration.as_millis() as u64);
        let receipt = json!({
            "protocol": wire::PROTOCOL,
            "loomId": loom_id,
            "contextId": id,
            "mcpHandle": format!("{PREFIX}{id}"),
            "pngSha256": value.digest,
            "expiresAtMs": expires,
        });
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| (503, "visual_context_busy"))?;
        entries.prune(Instant::now());
        if !entries.insert(Entry {
            id,
            value: Arc::new(value),
            until,
        }) {
            return Err((400, "invalid_visual_context"));
        }
        Ok(receipt)
    }

    pub fn list(&self) -> Option<Value> {
        let mut entries = self.entries.lock().ok()?;
        let now = Instant::now();
        entries.prune(now);
        let items = entries.queue.iter().rev().map(|entry| json!({
            "handle": format!("{PREFIX}{}", entry.id),
            "width": entry.value.size[0],
            "height": entry.value.size[1],
            "remainingSeconds": entry.until.duration_since(now).as_millis().div_ceil(1000) as u64,
            "intentNote": entry.value.note.as_text().chars().take(80).collect::<String>(),
        })).collect::<Vec<_>>();
        Some(json!({ "contexts": items }))
    }

    pub fn read(&self, id: &str) -> Option<Value> {
        let value = {
            let mut entries = self.entries.lock().ok()?;
            entries.prune(Instant::now());
            entries.read(id)?
        };
        let [w, h] = value.size;
        let mut text = format!("{w} × {h}\n{}", value.note.as_text());
        if let Some(ocr) = &value.ocr {
            text.push_str("\n\nOCR:\n");
            text.push_str(ocr.as_text());
        }
        // The MCP response intentionally transfers the image to the authorized client.
        // The server cannot revoke data already read or stop client-side retention.
        Some(json!({
            "content": [
                { "type": "image", "mimeType": "image/png", "data": STANDARD.encode(value.png.as_bytes()) },
                { "type": "text", "text": text }
            ],
            "isError": false
        }))
    }
}

#[cfg(test)]
#[path = "otter_visual_inbox_tests.rs"]
mod tests;
