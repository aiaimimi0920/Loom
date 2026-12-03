//! Publish a synchronized Surface generation while old, delete-sharing readers remain alive.
use std::{
    fs::{self, OpenOptions},
    io,
    mem::{offset_of, size_of},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_LOCK_VIOLATION,
        ERROR_NOT_SUPPORTED, ERROR_SHARING_VIOLATION,
    },
    Storage::FileSystem::{
        FileRenameInfoEx, SetFileInformationByHandle, DELETE, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_FLAG_WRITE_THROUGH, FILE_RENAME_INFO,
    },
};

pub(super) fn replace(source: &Path, destination: &Path) -> io::Result<()> {
    let name = destination.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "replacement needs a file name")
    })?;
    // Resolve only the parent: the destination entry may itself be a symlink.
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let path = fs::canonicalize(parent)?.join(name);
    let wide: Vec<_> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) || wide.len() >= u16::MAX as usize / 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid replacement path",
        ));
    }
    let bytes = wide.len() * size_of::<u16>();
    let start = offset_of!(FILE_RENAME_INFO, FileName);
    // Win32 also scans this absolute path as a NUL-terminated string while converting
    // it to an NT name. FileNameLength excludes the terminator; the buffer must not.
    let size = (start + bytes + size_of::<u16>()).max(size_of::<FILE_RENAME_INFO>());
    // usize alignment covers both the native handle and the UTF-16 trailing array.
    let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: the initialized, aligned buffer contains the fixed header and the full name.
    unsafe {
        (*info).Anonymous.Flags = 1 | 2; // FILE_RENAME_FLAG_REPLACE_IF_EXISTS | FILE_RENAME_FLAG_POSIX_SEMANTICS
        (*info).FileNameLength = bytes as u32;
        ptr::copy_nonoverlapping(
            wide.as_ptr(),
            buffer.as_mut_ptr().cast::<u8>().add(start).cast::<u16>(),
            wide.len(),
        );
    }
    for attempt in 1..=20 {
        let result = OpenOptions::new()
            .access_mode(DELETE)
            .custom_flags(FILE_FLAG_WRITE_THROUGH | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(source)
            .and_then(|file| {
                // SAFETY: both the source handle and the complete rename buffer outlive the call.
                let ok = unsafe {
                    SetFileInformationByHandle(
                        file.as_raw_handle(),
                        FileRenameInfoEx,
                        info.cast(),
                        size as u32,
                    )
                };
                if ok == 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        match result {
            Ok(()) => return Ok(()),
            Err(error) => match error.raw_os_error().map(|n| n as u32) {
                // Older systems/filesystems may only support ordinary write-through replacement.
                // Never unlink the destination to make an unsupported replacement succeed.
                Some(ERROR_INVALID_FUNCTION | ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED) => {
                    return loom_plugin_security::replace_file_atomic(source, destination);
                }
                Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
                    if attempt < 20 =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                _ => return Err(error),
            },
        }
    }
    unreachable!("last rename attempt returns its error")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, io::Read};
    use tempfile::tempdir;

    #[test]
    fn publishes_exact_long_paths_at_each_utf16_alignment() {
        let dir = tempdir().unwrap();
        let mut held = Vec::new();
        let parent = dir.path().join(format!(
            "loom-surface-store-continuous-events-{}",
            "12345678-9999-8888-7777-000000000000"
        ));
        fs::create_dir(&parent).unwrap();
        for i in 0..100u32 {
            // Exercise every pointer-alignment residue, including no spare trailing padding.
            let destination =
                parent.join(format!("instances-测试{}.json", "x".repeat(i as usize % 4)));
            let source = parent.join(format!("staged-{i}.json"));
            let value = i.to_le_bytes();
            fs::write(&source, value).unwrap();
            held.push(
                OpenOptions::new()
                    .read(true)
                    .share_mode(5)
                    .open(&source)
                    .unwrap(),
            );
            replace(&source, &destination).unwrap();
            assert_eq!(fs::read(destination).unwrap(), value);
            assert!(!source.exists());
        }
        assert_eq!(fs::read_dir(parent).unwrap().count(), 4);
    }

    #[test]
    fn published_path_advances_without_invalidating_old_readers_or_bypassing_share_denial() {
        let dir = tempdir().unwrap();
        let destination = dir.path().join("store.json");
        let source = dir.path().join("next.json");
        fs::write(&destination, b"old").unwrap();
        fs::write(&source, b"new").unwrap();
        let mut old = OpenOptions::new()
            .read(true)
            .share_mode(5)
            .open(&destination)
            .unwrap();
        let deny_delete = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&destination)
            .unwrap();
        let mut staged = OpenOptions::new()
            .read(true)
            .share_mode(5)
            .open(&source)
            .unwrap();
        assert!(replace(&source, &destination).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"old");
        drop(deny_delete);
        replace(&source, &destination).unwrap();
        let read = |file: &mut File| {
            let mut out = Vec::new();
            file.read_to_end(&mut out).unwrap();
            out
        };
        assert_eq!(fs::read(&destination).unwrap(), b"new");
        assert_eq!(read(&mut old), b"old");
        assert_eq!(read(&mut staged), b"new");
    }
}
