// Immutable package publication after manifest and publisher-signature validation.
use std::path::Path;

use crate::catalog::build_unified_catalog;
use crate::filesystem::ensure_write_parent;
use crate::indexes::assign_global_art_id;
use crate::manifest::catalog_entry_from_zip;
use crate::model::{PublishedArt, StoreError};
use crate::persistence::{lock_store, write_bytes_atomic, StagedWrite};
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
    // The catalog ignores temporary files. Flush new payloads before taking the shared
    // lock; only the winner of the version check can make its payload visible.
    let staged = if path.try_exists()? {
        None
    } else {
        Some(StagedWrite::new(&path, zip_bytes)?)
    };
    let _lock = lock_store(root)?;
    if let Some(existing) = build_unified_catalog(root)?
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
    ensure_write_parent(root, parent)?;
    if let Some(existing) = read_package_zip_version(root, entry.kind, &entry.id, &version)? {
        if art_zip_sha256_sidecar(&sidecar_id, &existing) != sidecar {
            return Err(StoreError::VersionConflict {
                id: entry.id,
                version,
            });
        }
    } else if let Some(staged) = staged {
        staged.commit()?;
    } else {
        // Recover if an operator removed a version between the preflight and the lock.
        write_bytes_atomic(&path, zip_bytes)?;
    }
    write_bytes_atomic(&path.with_extension("zip.sha256"), sidecar.as_bytes())?;
    let global_id = assign_global_art_id(root, &entry.qualified_id)?;
    Ok(PublishedArt {
        art_id: entry.id,
        kind: entry.kind,
        global_id,
    })
}
