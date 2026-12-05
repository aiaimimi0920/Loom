use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use loom_security::metadata_has_link_semantics;
use serde::Serialize;

use super::ModelError;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModelFile {
    name: String,
    bytes: u64,
}

pub(super) fn validate_name(name: &str) -> Result<(), ModelError> {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if name.len() <= 5
        || name.len() > 128
        || !name.to_ascii_lowercase().ends_with(".gguf")
        || name.contains("..")
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || reserved
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(ModelError::Invalid("invalid GGUF filename"));
    }
    Ok(())
}

/// Treat the configured control-plane root as the trust anchor. Its managed children
/// must be plain directories/files, not symbolic links or Windows reparse points.
pub(super) fn checked_dir(
    root: &Path,
    components: &[&str],
    create: bool,
) -> Result<PathBuf, ModelError> {
    if create {
        fs::create_dir_all(root)?;
    }
    let anchor = root.canonicalize()?;
    let mut path = anchor.clone();
    for component in components {
        path.push(component);
        if create {
            match fs::create_dir(&path) {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error.into()),
            }
        }
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_dir()
            || metadata_has_link_semantics(&meta)
            || !path.canonicalize()?.starts_with(&anchor)
        {
            return Err(ModelError::Invalid("unsafe AI model directory"));
        }
    }
    Ok(path)
}

pub(super) fn plain_file(path: &Path) -> Result<File, ModelError> {
    let before = fs::symlink_metadata(path)?;
    if !before.is_file() || metadata_has_link_semantics(&before) {
        return Err(ModelError::Invalid("unsafe AI model file"));
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    no_follow(&mut options);
    let file = options.open(path)?;
    if !file.metadata()?.is_file()
        || metadata_has_link_semantics(&file.metadata()?)
        || !path.canonicalize()?.starts_with(
            path.parent()
                .ok_or(ModelError::Invalid("invalid AI file path"))?
                .canonicalize()?,
        )
    {
        return Err(ModelError::Invalid("unsafe AI model file"));
    }
    Ok(file)
}

pub(super) fn no_follow(options: &mut fs::OpenOptions) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
}

pub(super) fn check_gguf(file: &mut File) -> Result<(), ModelError> {
    let mut header = [0; 4];
    if file.read_exact(&mut header).is_err() || &header != b"GGUF" {
        return Err(ModelError::Invalid("file does not have a GGUF header"));
    }
    Ok(())
}

pub(super) fn model_path(root: &Path, name: &str) -> Result<PathBuf, ModelError> {
    validate_name(name)?;
    let path = checked_dir(root, &["models"], false)?.join(name);
    check_gguf(&mut plain_file(&path)?)?;
    Ok(path)
}

pub(super) fn list(root: &Path) -> Result<Vec<ModelFile>, ModelError> {
    let dir = match checked_dir(root, &["models"], false) {
        Ok(dir) => dir,
        Err(ModelError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Vec::new())
        }
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)?.take(8192) {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if validate_name(&name).is_ok() {
            if let Ok(mut file) = plain_file(&entry.path()) {
                if check_gguf(&mut file).is_ok() {
                    files.push(ModelFile {
                        name,
                        bytes: file.metadata()?.len(),
                    });
                }
            }
        }
    }
    files.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}
