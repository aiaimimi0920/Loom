// Immutable package publication after manifest and publisher-signature validation.
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::catalog::build_unified_catalog;
use crate::filesystem::ensure_write_parent;
use crate::indexes::{
    prepare_global_art_id, read_global_art_id_snapshot, PreparedGlobalArtId, GLOBAL_ART_IDS_FILE,
};
use crate::manifest::catalog_entry_from_zip;
use crate::model::{PublishedArt, StoreError};
use crate::persistence::{lock_store, write_bytes_atomic, StagedWrite, StoreLock};
use crate::signature::verify_published_package_signature;
use crate::storage::{art_zip_sha256_sidecar, package_version_zip_path, read_package_zip_version};
use crate::validation::is_safe_art_id;

pub fn store_verified_published_zip(
    root: &Path,
    declared_id: Option<&str>,
    zip_bytes: &[u8],
) -> Result<PublishedArt, StoreError> {
    verify_published_package_signature(root, zip_bytes)?;
    store_published_zip(root, declared_id, zip_bytes)
}

pub fn store_published_zip(
    root: &Path,
    declared_id: Option<&str>,
    zip_bytes: &[u8],
) -> Result<PublishedArt, StoreError> {
    let entry = catalog_entry_from_zip(zip_bytes)?;
    if entry.id.is_empty() {
        return Err(StoreError::MissingManifest);
    }
    if !is_safe_art_id(&entry.id) {
        return Err(StoreError::InvalidArtId(entry.id));
    }
    if let Some(declared) = declared_id {
        let declared = declared.trim();
        if !declared.is_empty() && declared != entry.id {
            return Err(StoreError::ArtIdMismatch {
                declared: declared.to_owned(),
                manifest: entry.id,
            });
        }
    }
    let version = entry.latest_version;
    let path = package_version_zip_path(root, entry.kind, &entry.id, &version)?;
    let parent = path.parent().expect("versioned package parent");
    std::fs::create_dir_all(parent)?;
    ensure_write_parent(root, parent)?;
    let sidecar_id = format!("{}/{version}", entry.id);
    let sidecar = art_zip_sha256_sidecar(&sidecar_id, zip_bytes);
    let mut trace = PublicationTrace::default();
    // The catalog ignores temporary files. Flush new payloads before taking the shared
    // lock; only the winner of the version check can make its payload visible.
    let mut staged_zip = if path.try_exists()? {
        None
    } else {
        Some(trace.phase("stage ZIP", || StagedWrite::new(&path, zip_bytes))?)
    };
    let sidecar_path = path.with_extension("zip.sha256");
    let staged_sidecar = trace.phase("stage checksum", || {
        StagedWrite::new(&sidecar_path, sidecar.as_bytes())
    })?;
    let index_path = root.join(GLOBAL_ART_IDS_FILE);
    let (id_plan, _lock) =
        lock_with_prepared_id(root, &index_path, &entry.qualified_id, &mut trace)?;
    if let Some(existing) = trace
        .phase("scan catalog", || build_unified_catalog(root))?
        .into_iter()
        .find(|existing| existing.kind == entry.kind && existing.id == entry.id)
    {
        if existing.qualified_id != entry.qualified_id {
            return Err(StoreError::IdentityConflict {
                id: entry.id,
                existing: existing.qualified_id,
                incoming: entry.qualified_id,
            });
        }
    }
    trace.phase("check and commit ZIP", || {
        ensure_write_parent(root, parent)?;
        if let Some(existing) = read_package_zip_version(root, entry.kind, &entry.id, &version)? {
            if art_zip_sha256_sidecar(&sidecar_id, &existing) != sidecar {
                return Err(StoreError::VersionConflict {
                    id: entry.id.clone(),
                    version: version.clone(),
                });
            }
        } else if let Some(staged) = staged_zip.take() {
            staged.commit()?;
        } else {
            // Recover if an operator removed a version between the preflight and the lock.
            write_bytes_atomic(&path, zip_bytes)?;
        }
        Ok(())
    })?;
    trace.phase("commit checksum", || staged_sidecar.commit())?;
    let global_id = trace.phase("commit global ID", || id_plan.commit())?;
    Ok(PublishedArt {
        art_id: entry.id,
        kind: entry.kind,
        global_id,
    })
}

fn lock_with_prepared_id<'a>(
    root: &Path,
    index_path: &'a Path,
    qualified_id: &str,
    trace: &mut PublicationTrace,
) -> Result<(PreparedGlobalArtId<'a>, StoreLock), StoreError> {
    let read = || read_global_art_id_snapshot(root, index_path);
    let prepare = |snapshot| prepare_global_art_id(index_path, qualified_id, snapshot);
    for _ in 0..2 {
        // Don't overlap an index read handle with another publisher's Windows
        // replacement. Only decoding, allocation and staging run outside the lock.
        let snapshot = {
            let _lock = lock_store(root)?;
            trace.phase("read global ID snapshot", read)?
        };
        let plan = trace.phase("stage global ID", || prepare(snapshot))?;
        let lock = lock_store(root)?;
        if trace.phase("check global ID snapshot", || plan.is_current(root))? {
            return Ok((plan, lock));
        }
    }
    // With sustained index contention, serialize the last preparation instead of
    // retrying indefinitely. The existing lock wait remains bounded.
    let lock = lock_store(root)?;
    let plan = trace.phase("stage global ID under lock", || prepare(read()?))?;
    Ok((plan, lock))
}

#[derive(Default)]
struct PublicationTrace(Vec<(&'static str, Duration)>);

impl PublicationTrace {
    fn phase<T>(
        &mut self,
        phase: &'static str,
        run: impl FnOnce() -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let started = Instant::now();
        let result = run();
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_millis(250) {
            self.0.push((phase, elapsed));
        }
        result
    }
}

impl Drop for PublicationTrace {
    fn drop(&mut self) {
        // The trace outlives the lock so logging never adds to the critical section.
        for (phase, elapsed) in &self.0 {
            let _ = writeln!(
                std::io::stderr(),
                "art store: publication {phase} took {} ms",
                elapsed.as_millis()
            );
        }
    }
}
