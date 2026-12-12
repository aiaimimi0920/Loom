//! One immutable, already validated POST body per device. The device map only
//! hands out Arc handles; parsing and normalization never hold the map lock.

use super::{
    canonical_preview_roots, canvas_node_id, canvas_nodes, node_preview_sources,
    otter_canvas_source, preview_data_url_is_within_limit, sticker_manual_image_data_url,
    OtterCanvasDocument,
};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

mod retained;

pub(crate) struct RemoteCanvasSnapshot {
    body: Box<str>,
    path: PathBuf,
    pub(crate) updated_at_ms: u64,
    pub(crate) node_count: usize,
    // Keep alternating direct and Wall views warm without unbounded target churn.
    cached: Mutex<Vec<CachedTarget>>,
    #[cfg(test)]
    pub(crate) normalizations: std::sync::atomic::AtomicUsize,
}

struct CachedTarget {
    target: Box<str>,
    document: Arc<OtterCanvasDocument>,
    _reservation: retained::Reservation,
}

impl RemoteCanvasSnapshot {
    pub(crate) fn new(
        root: &Path,
        device_id: &str,
        body: &str,
        validated: &Value,
        updated_at_ms: u64,
    ) -> Self {
        // The sources list needs only accepted, distinct IDs, not a document
        // with resolved previews, graph edges and target-specific URLs.
        let node_count = canvas_nodes(validated, otter_canvas_source(validated))
            .iter()
            .filter_map(canvas_node_id)
            .collect::<HashSet<_>>()
            .len();
        Self {
            body: body.into(),
            path: root.join("otter-sync").join(format!("{device_id}.json")),
            updated_at_ms,
            node_count,
            cached: Mutex::new(Vec::new()),
            #[cfg(test)]
            normalizations: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    pub(crate) fn document(&self, target: &str) -> anyhow::Result<Arc<OtterCanvasDocument>> {
        // Coalesce readers of this version only. A replacement has a new
        // lock, even for a same-millisecond POST with identical length.
        let mut slot = self
            .cached
            .lock()
            .map_err(|_| anyhow::anyhow!("Otter remote canvas cache unavailable"))?;
        if let Some(i) = slot.iter().position(|item| item.target.as_ref() == target) {
            let hit = &slot[i];
            if hit.document.preview_roots()
                == canonical_preview_roots(self.path.parent().unwrap_or_else(|| Path::new(".")))
            {
                let document = Arc::clone(&hit.document);
                slot[i..].rotate_left(1);
                return Ok(document);
            }
            slot.clear();
        }
        #[cfg(test)]
        self.normalizations
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Keep only the bounded original UTF-8 between requests, not a second
        // potentially much larger serde tree. Exact bytes contribute to revision.
        let root: Value = serde_json::from_str(&self.body)?;
        let reusable = has_only_inline_previews(&root);
        let document = Arc::new(
            OtterCanvasDocument::from_serialized_root(
                &self.path,
                self.body.as_bytes(),
                root,
                Some(self.updated_at_ms.to_string()),
            )
            .with_target_preview_urls(Some(target)),
        );
        if reusable {
            if slot.len() == 2 {
                slot.remove(0);
            }
            if let Some(reservation) = retained::Reservation::acquire(&document, target) {
                slot.push(CachedTarget {
                    target: target.into(),
                    document: Arc::clone(&document),
                    _reservation: reservation,
                });
            }
        }
        Ok(document)
    }
}

// Never persist a filesystem resolution (including a currently missing file).
// Do not stat additional, potentially untrusted fallback paths just to cache.
fn has_only_inline_previews(root: &Value) -> bool {
    canvas_nodes(root, otter_canvas_source(root))
        .iter()
        .all(|node| {
            node_preview_sources(node)
                .into_iter()
                .chain(sticker_manual_image_data_url(node))
                .all(|candidate| preview_data_url_is_within_limit(&candidate))
        })
}

#[cfg(test)]
mod tests;
