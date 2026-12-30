// Callers must resolve the authorized document and node before looking up bytes.
use super::{preview_image_type, PreviewImageError};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock, Weak};

const MAX_ENTRIES: usize = 64;
pub(super) static CACHE: PreviewCache = PreviewCache::new(32 * 1024 * 1024);

type Decoded = Result<(&'static str, Arc<Vec<u8>>), PreviewImageError>;
type Slot = Arc<OnceLock<Decoded>>;

struct Entry {
    source: Weak<str>,
    charge: usize,
    slot: Slot,
}

pub(super) struct PreviewCache {
    budget: usize,
    entries: Mutex<VecDeque<Entry>>,
}

impl PreviewCache {
    const fn new(budget: usize) -> Self {
        Self {
            budget,
            entries: Mutex::new(VecDeque::new()),
        }
    }

    pub(super) fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub(super) fn resolve(&self, source: &Arc<str>) -> Decoded {
        self.resolve_with(source, || {
            let bytes = loom_image_io::decode_data_url_bytes(source)
                .map_err(|_| PreviewImageError::Unsupported)?;
            Ok((preview_image_type(&bytes)?, Arc::new(bytes)))
        })
    }

    fn resolve_with(&self, source: &Arc<str>, decode: impl FnOnce() -> Decoded) -> Decoded {
        let Some(slot) = self.reserve(source) else {
            return decode();
        };
        // Serialize misses only for this immutable image, never across images or socket I/O.
        let result = slot.get_or_init(decode);
        if !matches!(result, Ok((_, bytes)) if bytes.capacity() <= source.len()) {
            self.entries
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|entry| !Arc::ptr_eq(&entry.slot, &slot));
        }
        result.clone()
    }

    fn reserve(&self, source: &Arc<str>) -> Option<Slot> {
        // Weak<str> keeps its inline allocation alive. Charge both it and a
        // conservative full encoded length for the decoded Vec before starting.
        let charge = source.len().checked_mul(2)?;
        if charge > self.budget {
            return None;
        }
        let key = Arc::downgrade(source);
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|entry| entry.source.strong_count() != 0);
        if let Some(index) = entries.iter().position(|entry| entry.source.ptr_eq(&key)) {
            let hit = entries.remove(index)?;
            let slot = hit.slot.clone();
            entries.push_back(hit);
            return Some(slot);
        }
        let mut used = entries.iter().map(|entry| entry.charge).sum::<usize>();
        while entries.len() >= MAX_ENTRIES || used > self.budget - charge {
            used -= entries.pop_front()?.charge;
        }
        let slot = Arc::new(OnceLock::new());
        entries.push_back(Entry {
            source: key,
            charge,
            slot: slot.clone(),
        });
        Some(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn concurrent_preview_misses_decode_once_and_clear_does_not_cancel_readers() {
        let cache = PreviewCache::new(1024);
        let source: Arc<str> = "data:image/png;base64,iVBORw==".into();
        let calls = AtomicUsize::new(0);
        let start = std::sync::Barrier::new(8);
        let responses = std::thread::scope(|scope| {
            let readers: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        cache
                            .resolve_with(&source, || {
                                calls.fetch_add(1, Ordering::Relaxed);
                                Ok(("image/png", Arc::new(vec![137, 80, 78, 71])))
                            })
                            .unwrap()
                            .1
                    })
                })
                .collect();
            readers
                .into_iter()
                .map(|r| r.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(responses
            .iter()
            .all(|body| Arc::ptr_eq(body, &responses[0])));
        cache.clear();
        let (_, next) = cache.resolve(&source).unwrap();
        assert!(!Arc::ptr_eq(&next, &responses[0]));
        assert_eq!(next, responses[0]);
    }

    #[test]
    fn preview_budget_evicts_least_recent_and_does_not_pin_dead_sources() {
        let make = || Arc::<str>::from("data:image/png;base64,iVBORw==");
        let (a, b, c) = (make(), make(), make());
        let cache = PreviewCache::new(4 * a.len());
        let first = cache.resolve(&a).unwrap().1;
        let second = cache.resolve(&b).unwrap().1;
        assert!(Arc::ptr_eq(&first, &cache.resolve(&a).unwrap().1));
        cache.resolve(&c).unwrap();
        assert!(Arc::ptr_eq(&first, &cache.resolve(&a).unwrap().1));
        assert!(!Arc::ptr_eq(&second, &cache.resolve(&b).unwrap().1));
        assert_eq!(Arc::strong_count(&a), 1);
        drop(a);
        cache.resolve(&b).unwrap();
        assert_eq!(cache.entries.lock().unwrap().len(), 1);
        assert_eq!(Arc::strong_count(&first), 1);
    }

    #[test]
    fn preview_cache_bypasses_large_inputs_and_does_not_keep_errors() {
        let source: Arc<str> = "data:image/png;base64,iVBORw==".into();
        let cache = PreviewCache::new(2 * source.len() - 1);
        assert!(cache.resolve(&source).is_ok());
        assert!(cache.entries.lock().unwrap().is_empty());
        let cache = PreviewCache::new(8192);
        let invalid: Arc<str> = "data:image/png;base64,YWJj".into();
        assert!(cache.resolve(&invalid).is_err());
        assert!(cache.entries.lock().unwrap().is_empty());
        let images: Vec<_> = (0..MAX_ENTRIES + 1)
            .map(|_| Arc::<str>::from(source.as_ref()))
            .collect();
        for image in &images {
            cache.resolve(image).unwrap();
        }
        assert_eq!(cache.entries.lock().unwrap().len(), MAX_ENTRIES);
    }
}
