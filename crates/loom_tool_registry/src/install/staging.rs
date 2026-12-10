//! Validate the actual package before its manifest can drive installation.
use super::*;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_ART_MANIFEST_BYTES: u64 = 1024 * 1024;
static STAGING_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct ArtStaging(PathBuf);

impl ArtStaging {
    fn new(root: &Path) -> Result<Self, ArtInstallError> {
        std::fs::create_dir_all(root)?;
        let metadata = std::fs::symlink_metadata(root)?;
        if !metadata.is_dir() || metadata_has_link_semantics(&metadata) {
            return Err(ArtInstallError::InvalidPackage(
                "Art staging requires a plain control-plane directory".to_owned(),
            ));
        }
        let root = root.canonicalize()?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        for _ in 0..16 {
            let sequence = STAGING_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!(
                ".loom-art-stage-{}-{nonce}-{sequence}",
                std::process::id()
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    let staging = Self(path);
                    loom_plugin_security::restrict_private_path_permissions(staging.path(), true)?;
                    return Ok(staging);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(std::io::Error::new(ErrorKind::AlreadyExists, "could not reserve Art staging").into())
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ArtStaging {
    fn drop(&mut self) {
        let _ = remove_tree(&self.0);
    }
}

pub(super) struct StagedArt {
    pub(super) directory: ArtStaging,
    pub(super) tool: ToolDefinition,
    pub(super) qualified_id: String,
    pub(super) security: ArtPackageSecurityMetadata,
    pub(super) installed_files: Vec<String>,
    pub(super) trust_status: PackageTrustStatus,
}

pub(super) fn stage_art(
    zip_bytes: &[u8],
    root: &Path,
    source: ArtInstallSource,
) -> Result<StagedArt, ArtInstallError> {
    let directory = ArtStaging::new(root)?;
    let installed_files = crate::secure_zip::extract_zip_securely(zip_bytes, directory.path())
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
    if !installed_files.iter().any(|file| file == MANIFEST_NAME) {
        return Err(ArtInstallError::MissingManifest);
    }
    let manifest = crate::private_store::read_bounded_regular_file(
        &directory.path().join(MANIFEST_NAME),
        MAX_ART_MANIFEST_BYTES,
    )?;
    let tool: ToolDefinition = serde_json::from_slice(&manifest)?;
    if !is_safe_art_id(&tool.id) {
        return Err(ArtInstallError::InvalidArtId(tool.id));
    }
    tool.validate()
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
    let qualified_id = qualified_art_id(&tool)?;
    let security = read_art_package_security(&tool);
    // The verifier omits the signature document from the digest. The Art manifest
    // itself must never be that document, even if it also parses as a signature.
    if security
        .signature
        .as_ref()
        .is_some_and(|signature| signature.file.eq_ignore_ascii_case(MANIFEST_NAME))
    {
        return Err(ArtInstallError::InvalidPackage(
            "Art manifest must be covered by the package signature".to_owned(),
        ));
    }
    let trust_store = TrustStore::load(&root.join("plugin-trust.json"))
        .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
    let trust_status = verify_package_signature(
        directory.path(),
        security.publisher.as_ref(),
        security.signature.as_ref(),
        &trust_store,
    )
    .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
    if source == ArtInstallSource::ExternalPackage {
        trust_store
            .effective_policy()
            .enforce(trust_status.clone())
            .map_err(|error| ArtInstallError::InvalidPackage(error.to_string()))?;
    }
    required_art_package_version(&security)?;
    Ok(StagedArt {
        directory,
        tool,
        qualified_id,
        security,
        installed_files,
        trust_status,
    })
}
