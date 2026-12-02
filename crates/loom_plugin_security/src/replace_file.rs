//! Publish a caller-owned, already flushed temporary file without following its destination entry.
use std::{io, path::Path};

/// Atomically rename the staged file. The caller owns ACLs, parent-directory sync and cleanup.
pub fn replace_file_atomic(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(not(windows))]
    return std::fs::rename(source, destination);
    #[cfg(windows)]
    return replace_windows(source, destination);
}

#[cfg(windows)]
fn replace_windows(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    fn entry_path(path: &Path) -> io::Result<Vec<u16>> {
        let name = path.file_name().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "replacement needs a file name")
        })?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        // canonicalize returns an absolute extended-length Windows path. Resolve the parent
        // only: replacing a final symlink must never overwrite that symlink's target.
        let absolute = std::fs::canonicalize(parent)?.join(name);
        let mut wide: Vec<_> = absolute.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "replacement path contains NUL",
            ));
        }
        wide.push(0);
        Ok(wide)
    }

    let source = entry_path(source)?;
    let destination = entry_path(destination)?;
    for attempt in 1..=20 {
        let moved = unsafe {
            MoveFileExW(
                source.as_ptr(),
                destination.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if attempt == 20
            || !matches!(
                error.raw_os_error().map(|n| n as u32),
                Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
            )
        {
            return Err(error);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    unreachable!("last replacement attempt returns its error")
}
