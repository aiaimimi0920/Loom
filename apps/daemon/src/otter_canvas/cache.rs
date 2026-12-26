// One bounded active document. Byte identity protects same-size/timestamp session rewrites;
// candidate metadata also tracks missing files, symlink retargeting and allowed-root changes.
#[derive(Default)]
pub(crate) struct OtterCanvasDocumentCache {
    entry: Option<CachedDocument>,
    superseded: Option<SupersededCheckpoint>,
}

// When live wins, the normalized entry belongs to live. Keep at most one small
// validated disk input, not its parsed tree or any resolved preview resources.
const MAX_SUPERSEDED_CHECKPOINT_BYTES: usize = 8 * 1024 * 1024;

struct SupersededCheckpoint {
    path: PathBuf,
    bytes: Box<[u8]>,
    revision: u64,
}

enum CachedCanvasSource {
    Live,
    // Plain reads allow documents without a supported sync revision.
    Disk(Option<u64>),
}

struct CachedDocument {
    path: PathBuf,
    bytes: Vec<u8>,
    source: CachedCanvasSource,
    updated_at: Option<String>,
    candidates: Vec<PathBuf>,
    roots: Vec<PathBuf>,
    stamps: Vec<Option<(PathBuf, u64, Option<std::time::SystemTime>)>>,
    document: std::sync::Arc<OtterCanvasDocument>,
}

impl OtterCanvasDocumentCache {
    /// Keep a synchronized live document until the same file supplies a newer valid checkpoint.
    pub(super) fn newer_checkpoint(
        &mut self,
        path: &Path,
        revision: u64,
    ) -> Option<std::sync::Arc<OtterCanvasDocument>> {
        let prior = self.superseded.take();
        let bytes = read_session_bytes(path).ok()?;
        if let Some(prior) = prior {
            if prior.path == path && prior.revision <= revision && prior.bytes.as_ref() == bytes {
                self.superseded = Some(prior);
                return None;
            }
        }
        if let Some(document) = self.cached_disk(path, &bytes, Some(revision)) {
            return Some(document);
        }
        let (bytes, root) = read_session_value_starting_with(path, Some(bytes)).ok()??;
        let disk = super::otter_session_document_revision(&root).ok()?;
        if disk <= revision {
            if bytes.len() <= MAX_SUPERSEDED_CHECKPOINT_BYTES {
                self.superseded = Some(SupersededCheckpoint {
                    path: path.to_path_buf(),
                    bytes: bytes.into_boxed_slice(),
                    revision: disk,
                });
            }
            return None;
        }
        Some(self.build(
            path,
            bytes,
            root,
            modified_at_millis(path),
            CachedCanvasSource::Disk(Some(disk)),
        ))
    }

    pub(crate) fn read(
        &mut self,
        path: &Path,
    ) -> Result<std::sync::Arc<OtterCanvasDocument>, OtterCanvasError> {
        self.superseded = None;
        let bytes = match read_session_bytes(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                self.entry = None;
                return Ok(std::sync::Arc::new(OtterCanvasDocument::missing()));
            }
            Err(error) => return Err(error.into()),
        };
        if let Some(document) = self.cached_disk(path, &bytes, None) {
            return Ok(document);
        }
        // Preserve the bounded reader's retry/depth contracts on a changed or invalid file.
        let Some((bytes, root)) = read_session_value_starting_with(path, Some(bytes))? else {
            self.entry = None;
            return Ok(std::sync::Arc::new(OtterCanvasDocument::missing()));
        };
        let revision = super::otter_session_document_revision(&root).ok();
        Ok(self.build(
            path,
            bytes,
            root,
            modified_at_millis(path),
            CachedCanvasSource::Disk(revision),
        ))
    }

    pub(crate) fn serialized(
        &mut self,
        path: &Path,
        bytes: &[u8],
        root: &Value,
        updated_at: &Option<String>,
    ) -> std::sync::Arc<OtterCanvasDocument> {
        self.cached(path, bytes, updated_at).unwrap_or_else(|| {
            self.build(
                path,
                bytes.to_vec(),
                root.clone(),
                updated_at.clone(),
                CachedCanvasSource::Live,
            )
        })
    }

    fn cached_disk(
        &self,
        path: &Path,
        bytes: &[u8],
        live_revision: Option<u64>,
    ) -> Option<std::sync::Arc<OtterCanvasDocument>> {
        // Matching a live snapshot does not establish disk size/depth validation.
        let CachedCanvasSource::Disk(revision) = self.entry.as_ref()?.source else {
            return None;
        };
        if let Some(live) = live_revision {
            if revision? <= live {
                return None;
            }
        }
        self.cached(path, bytes, &modified_at_millis(path))
    }

    fn cached(
        &self,
        path: &Path,
        bytes: &[u8],
        updated_at: &Option<String>,
    ) -> Option<std::sync::Arc<OtterCanvasDocument>> {
        let entry = self.entry.as_ref()?;
        if entry.path != path || entry.bytes != bytes || &entry.updated_at != updated_at {
            return None;
        }
        let roots = canonical_preview_roots(path.parent().unwrap_or_else(|| Path::new(".")));
        (roots == entry.roots && candidate_stamps(&entry.candidates, &roots) == entry.stamps)
            .then(|| std::sync::Arc::clone(&entry.document))
    }

    fn build(
        &mut self,
        path: &Path,
        bytes: Vec<u8>,
        root: Value,
        updated_at: Option<String>,
        source: CachedCanvasSource,
    ) -> std::sync::Arc<OtterCanvasDocument> {
        let directory = path.parent().unwrap_or_else(|| Path::new("."));
        let roots = canonical_preview_roots(directory);
        let mut candidates = canvas_nodes(&root, otter_canvas_source(&root))
            .iter()
            .flat_map(|node| node_preview_sources(node))
            .filter(|source| !source.starts_with("data:"))
            .map(|source| {
                let candidate = PathBuf::from(source);
                if candidate.is_absolute() {
                    candidate
                } else {
                    directory.join(candidate)
                }
            })
            .collect::<Vec<_>>();
        candidates.sort();
        candidates.dedup();
        let stamps = candidate_stamps(&candidates, &roots);
        let document = std::sync::Arc::new(OtterCanvasDocument::from_serialized_root_with_roots(
            path,
            &bytes,
            root,
            updated_at.clone(),
            roots.clone(),
        ));
        // A file/root that moved while normalizing must be revisited by the next caller.
        if roots == canonical_preview_roots(directory)
            && stamps == candidate_stamps(&candidates, &roots)
        {
            self.entry = Some(CachedDocument {
                path: path.to_path_buf(),
                bytes,
                source,
                updated_at,
                candidates,
                roots,
                stamps,
                document: std::sync::Arc::clone(&document),
            });
        } else {
            self.entry = None;
        }
        document
    }
}

fn candidate_stamps(
    paths: &[PathBuf],
    roots: &[PathBuf],
) -> Vec<Option<(PathBuf, u64, Option<std::time::SystemTime>)>> {
    paths
        .iter()
        .map(|path| {
            let canonical = fs::canonicalize(path).ok()?;
            if !roots.iter().any(|root| canonical.starts_with(root)) {
                return None;
            }
            let metadata = fs::metadata(&canonical).ok()?;
            if !metadata.is_file() {
                return None;
            }
            Some((canonical, metadata.len(), metadata.modified().ok()))
        })
        .collect()
}
