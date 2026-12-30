//! Pin a local administrator's exact adapter configuration, not a mutable path.
use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io::Read};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    path: PathBuf,
    digest: String,
}

fn load(root: &Path, projects: &Path, path: &Path) -> UplinkResult<Vec<u8>> {
    let bad = || err(400, "orch_herdr_config_invalid");
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(bad());
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(b'C')))
    {
        return Err(bad());
    }
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = part.symlink_metadata().map_err(|_| bad())?;
        if loom_security::metadata_has_link_semantics(&meta) || (part == path && !meta.is_file()) {
            return Err(bad());
        }
    }
    let file = fs::canonicalize(path).map_err(|_| bad())?;
    for dir in [root, projects] {
        if file.starts_with(fs::canonicalize(dir).map_err(|_| bad())?) {
            return Err(bad());
        }
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| bad())?
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| bad())?;
    if bytes.is_empty() || bytes.len() > 65536 || std::str::from_utf8(&bytes).is_err() {
        return Err(bad());
    }
    Ok(bytes)
}

impl Config {
    pub(super) fn approve(root: &Path, projects: &Path, path: PathBuf) -> UplinkResult<Self> {
        if !cfg!(windows) {
            return Err(err(400, "orch_herdr_unsupported"));
        }
        let digest = format!("{:x}", Sha256::digest(load(root, projects, &path)?));
        Ok(Self { path, digest })
    }
    pub(super) fn snapshot(
        &self,
        root: &Path,
        projects: &Path,
        dir: &Path,
    ) -> UplinkResult<PathBuf> {
        let bytes = load(root, projects, &self.path)?;
        if format!("{:x}", Sha256::digest(&bytes)) != self.digest {
            return Err(err(409, "orch_herdr_config_changed"));
        }
        let path = dir.join("approved-herdr.toml");
        crate::write_bytes_atomically(&path, &bytes, crate::AtomicWritePermissions::Restrict)
            .map_err(|_| err(500, "orch_herdr_snapshot_failed"))?;
        Ok(path)
    }
}
