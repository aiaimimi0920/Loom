//! Admission budget for derived documents, separate from the 32 × 6 MiB
//! source payload contract. Exhaustion bypasses reuse, never rejects a POST.

use super::super::{OtterCanvasDocument, OtterCanvasNode, OtterCanvasPreviewSource};
use serde_json::Value;
use std::mem::size_of;
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_CACHED_BYTES: usize = 32 * 1024 * 1024;
static CACHED_BYTES: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Reservation {
    used: &'static AtomicUsize,
    charge: usize,
}

impl Reservation {
    pub(super) fn acquire(document: &OtterCanvasDocument, target: &str) -> Option<Self> {
        let charge = usize::try_from(estimated_bytes(document) + target.len() as u64).ok()?;
        Self::reserve(&CACHED_BYTES, charge)
    }

    fn reserve(used: &'static AtomicUsize, charge: usize) -> Option<Self> {
        used.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
            used.checked_add(charge)
                .filter(|sum| *sum <= MAX_CACHED_BYTES)
        })
        .ok()?;
        Some(Self { used, charge })
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.used.fetch_sub(self.charge, Ordering::Relaxed);
    }
}

// Charge each preview in full even when shared, including both Arc counters.
// Other buffers are charged by capacity. This estimates retained payload,
// not allocator metadata or memory held by in-flight request readers.
fn estimated_bytes(document: &OtterCanvasDocument) -> u64 {
    let snapshot = &document.snapshot;
    let mut total = size_of::<OtterCanvasDocument>() as u64
        + text(&snapshot.revision)
        + optional(&snapshot.updated_at)
        + optional(&snapshot.workflow_id)
        + sequence(&snapshot.warnings, text)
        + sequence(&snapshot.nodes, node_bytes)
        + sequence(&snapshot.edges, |edge| {
            text(&edge.id)
                + text(&edge.source_node_id)
                + text(&edge.target_node_id)
                + optional(&edge.source_port_id)
                + optional(&edge.target_port_id)
        })
        + sequence(&document.groups, |group| {
            text(&group.id) + text(&group.name)
        })
        + sequence(&document.preview_roots, |path| path.capacity() as u64);
    // Include spare hash buckets, control bytes and the tiny-table case.
    let bucket = size_of::<(String, OtterCanvasPreviewSource)>() as u64 + 1;
    total += (document.preview_sources.capacity() as u64 * 2 + 4) * bucket;
    for (id, source) in &document.preview_sources {
        total += text(id)
            + match source {
                OtterCanvasPreviewSource::File(path) => path.capacity() as u64,
                OtterCanvasPreviewSource::DataUrl(data) => {
                    data.len() as u64 + 2 * size_of::<usize>() as u64
                }
            };
    }
    total
}

fn node_bytes(node: &OtterCanvasNode) -> u64 {
    text(&node.id)
        + text(&node.component_id)
        + text(&node.workflow_node_id)
        + sequence(&node.upstream_workflow_node_ids, text)
        + text(&node.label)
        + optional(&node.art_id)
        + optional(&node.preview_url)
        + text(&node.status)
        + optional(&node.error_message)
        + optional(&node.group_id)
        + sequence(&node.input_ports, |port| text(&port.id) + text(&port.label))
        + sequence(&node.output_ports, |port| {
            text(&port.id) + text(&port.label)
        })
        + sequence(&node.result_candidates, |item| {
            text(&item.image_url)
                + optional(&item.title)
                + optional(&item.thumbnail)
                + optional(&item.preview)
                + optional(&item.thumbnail_url)
                + optional(&item.source_page_url)
        })
        + json_bytes(&node.params)
}

fn text(value: &String) -> u64 {
    value.capacity() as u64
}

fn optional(value: &Option<String>) -> u64 {
    value.as_ref().map_or(0, text)
}

fn sequence<T>(values: &Vec<T>, nested: impl Fn(&T) -> u64) -> u64 {
    values.capacity() as u64 * size_of::<T>() as u64 + values.iter().map(nested).sum::<u64>()
}

fn json_bytes(value: &Value) -> u64 {
    match value {
        Value::String(s) => text(s),
        Value::Array(values) => sequence(values, json_bytes),
        // Conservative allowance for a sparsely occupied serde_json map
        // (including the B-tree node for a one-field object).
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| 1024 + text(key) + json_bytes(value))
            .sum(),
        _ => 0,
    }
}

#[test]
fn remote_canvas_budget_charges_shared_previews_and_releases_each_reservation() {
    static USED: AtomicUsize = AtomicUsize::new(0);
    let mut document = OtterCanvasDocument::missing();
    let before = estimated_bytes(&document);
    let payload: std::sync::Arc<str> = "A".repeat(4096).into();
    for id in ["a", "b"] {
        document.preview_sources.insert(
            id.to_owned(),
            OtterCanvasPreviewSource::DataUrl(payload.clone()),
        );
    }
    let charge = estimated_bytes(&document) as usize;
    assert!(charge >= before as usize + 2 * payload.len());
    let first = Reservation::reserve(&USED, charge).unwrap();
    let second = Reservation::reserve(&USED, MAX_CACHED_BYTES - charge).unwrap();
    assert!(Reservation::reserve(&USED, 1).is_none());
    assert!(Reservation::reserve(&USED, usize::MAX).is_none());
    assert_eq!(USED.load(Ordering::Relaxed), MAX_CACHED_BYTES);
    drop(first);
    assert_eq!(USED.load(Ordering::Relaxed), MAX_CACHED_BYTES - charge);
    drop(second);
    assert_eq!(USED.load(Ordering::Relaxed), 0);
}
