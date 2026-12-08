//! A packaged JavaScript entry may only launch a bundled interpreter recorded at install.
use super::*;
use crate::mcp::node_runtime::{bundled_candidates, is_javascript_entry};

pub(super) fn verify(
    command: &Path,
    resolved_root: &Path,
    state: &McpServerPackageState,
    active: &McpPackageActiveState,
) -> Result<Option<PathBuf>, McpPackageError> {
    if !is_javascript_entry(command) {
        return Ok(None);
    }
    for candidate in bundled_candidates(command, cfg!(windows)) {
        let key = candidate
            .strip_prefix(&state.package_dir)
            .ok()
            .and_then(package_key)
            .ok_or_else(|| McpPackageError::UnsafePath(candidate.display().to_string()))?;
        let invalid =
            || McpPackageError::Integrity(format!("invalid bundled Node runtime `{key}`"));
        let recorded = state.files.get(&key);
        let expected = active.files.get(&key);
        let metadata = match fs::symlink_metadata(&candidate) {
            Ok(metadata) => metadata,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && recorded.is_none()
                    && expected.is_none() =>
            {
                continue;
            }
            Err(_) => return Err(invalid()),
        };
        let expected = expected.ok_or_else(invalid)?;
        if recorded.is_some_and(|digest| !digest.eq_ignore_ascii_case(expected))
            || !metadata.is_file()
            || metadata_is_link_or_reparse(&metadata)
            || metadata.len() > MAX_EXTRACTED_BYTES
            || !fs::canonicalize(&candidate)?.starts_with(resolved_root)
            || !file_digest(&candidate)?.eq_ignore_ascii_case(expected)
        {
            return Err(invalid());
        }
        return Ok(Some(candidate));
    }
    Ok(None)
}
