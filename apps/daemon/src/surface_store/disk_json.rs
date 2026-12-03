//! Borrow immutable JSON fragments from a pinned store generation, not its replaceable path.
use std::{
    cell::RefCell,
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
    path::Path,
    sync::{Arc, Mutex},
};

use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

use super::MAX_SURFACE_STORE_BYTES;

#[cfg(windows)]
#[path = "generation_windows.rs"]
mod generation_windows;

pub(super) fn replace_generation(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return generation_windows::replace(source, destination);
    #[cfg(not(windows))]
    return loom_plugin_security::replace_file_atomic(source, destination);
}

#[derive(Clone, Debug)]
pub(super) struct DiskSource(Arc<Mutex<File>>);

#[derive(Clone, Debug)]
pub(super) struct DiskJson {
    source: DiskSource,
    offset: u64,
    length: usize,
    digest: [u8; 32],
}

impl PartialEq for DiskJson {
    fn eq(&self, other: &Self) -> bool {
        self.length == other.length && self.digest == other.digest
    }
}

struct Input {
    source: DiskSource,
    range: Range<usize>,
}

thread_local! {
    static INPUT: RefCell<Option<Input>> = const { RefCell::new(None) };
}

struct RestoreInput(Option<Input>);

impl Drop for RestoreInput {
    fn drop(&mut self) {
        INPUT.with(|slot| slot.replace(self.0.take()));
    }
}

impl DiskSource {
    fn open_read_only(path: &Path) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_SHARE_READ | FILE_SHARE_DELETE: allow atomic replacement, never in-place edits.
            options.share_mode(0x1 | 0x4);
        }
        options.open(path)
    }

    pub(super) fn open(path: &Path) -> io::Result<(Self, Vec<u8>)> {
        let mut file = Self::open_read_only(path)?;
        let limit = MAX_SURFACE_STORE_BYTES as u64;
        let len = file.metadata()?.len();
        let oversized = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Surface store exceeds byte limit",
            )
        };
        if len > limit {
            return Err(oversized());
        }
        let mut bytes = Vec::with_capacity(len as usize);
        (&mut file).take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_SURFACE_STORE_BYTES {
            return Err(oversized());
        }
        Ok((Self(Arc::new(Mutex::new(file))), bytes))
    }

    pub(super) fn pin_written(path: &Path, expected: &[u8]) -> io::Result<Self> {
        let mut file = Self::open_read_only(path)?;
        let mismatch = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Surface store file does not match the serialized generation",
            )
        };
        if expected.len() > MAX_SURFACE_STORE_BYTES
            || file.metadata()?.len() != expected.len() as u64
        {
            return Err(mismatch());
        }
        let mut scratch = [0; 16 * 1024];
        for chunk in expected.chunks(scratch.len()) {
            let actual = &mut scratch[..chunk.len()];
            file.read_exact(actual)?;
            if actual != chunk {
                return Err(mismatch());
            }
        }
        match file.read_exact(&mut scratch[..1]) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                Ok(Self(Arc::new(Mutex::new(file))))
            }
            Err(error) => Err(error),
            Ok(()) => Err(mismatch()),
        }
    }

    pub(super) fn with_input<T>(&self, whole: &[u8], f: impl FnOnce() -> T) -> T {
        let input = Input {
            source: self.clone(),
            range: addresses(whole),
        };
        // `whole` stays borrowed for the synchronous callback. TLS holds only numbers,
        // never dereferences them, and releases its RefCell borrow before invoking user code.
        let _restore = RestoreInput(INPUT.with(|slot| slot.replace(Some(input))));
        f()
    }

    #[cfg(test)]
    pub(super) fn capture(&self, whole: &[u8], part: &RawValue) -> io::Result<DiskJson> {
        self.capture_range(&addresses(whole), part).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "JSON is outside the store input",
            )
        })
    }

    fn capture_range(&self, whole: &Range<usize>, part: &RawValue) -> Option<DiskJson> {
        let bytes = part.get().as_bytes();
        let part = addresses(bytes);
        if part.start < whole.start || part.end > whole.end {
            return None;
        }
        Some(DiskJson {
            source: self.clone(),
            offset: (part.start - whole.start) as u64,
            length: bytes.len(),
            digest: Sha256::digest(bytes).into(),
        })
    }
}

fn addresses(bytes: &[u8]) -> Range<usize> {
    let pointers = bytes.as_ptr_range();
    pointers.start.addr()..pointers.end.addr()
}

pub(super) fn is_active() -> bool {
    INPUT.with(|slot| slot.borrow().is_some())
}

pub(super) fn capture_current(raw: &RawValue) -> io::Result<Option<DiskJson>> {
    INPUT.with(|slot| {
        Ok(slot
            .borrow()
            .as_ref()
            .and_then(|input| input.source.capture_range(&input.range, raw)))
    })
}

impl DiskJson {
    pub(super) fn read(&self) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; self.length];
        {
            let mut file = self
                .source
                .0
                .lock()
                .map_err(|_| io::Error::other("Surface store lock poisoned"))?;
            file.seek(SeekFrom::Start(self.offset))?;
            file.read_exact(&mut bytes)?;
        }
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        if digest != self.digest {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Surface store JSON changed after loading",
            ));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, panic::catch_unwind};
    use tempfile::tempdir;

    #[test]
    fn pin_written_checks_length_and_late_bytes_before_returning_a_readable_source() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("store.json");
        let mut expected = vec![b' '; 40 * 1024];
        expected.extend_from_slice(b"true");
        fs::write(&path, &expected).unwrap();
        let source = DiskSource::pin_written(&path, &expected).unwrap();
        let raw = serde_json::from_slice(&expected).unwrap();
        assert_eq!(
            source.capture(&expected, raw).unwrap().read().unwrap(),
            b"true"
        );
        assert!(DiskSource::pin_written(&path, &expected[1..]).is_err());
        expected[40 * 1024] = b'f';
        assert!(DiskSource::pin_written(&path, &expected).is_err());
    }

    #[test]
    fn captures_only_borrowed_values_and_restores_nested_scope_on_panic() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("store.json");
        fs::write(&path, br#"["alpha","omega"]"#).unwrap();
        let (source, bytes) = DiskSource::open(&path).unwrap();
        let raw: Vec<&RawValue> = serde_json::from_slice(&bytes).unwrap();
        let owned = raw[0].to_owned();
        assert!(source.capture(&bytes, &owned).is_err());
        let first = source.with_input(&bytes, || {
            assert!(capture_current(&owned).unwrap().is_none());
            assert!(catch_unwind(|| source.with_input(&[], || {
                assert!(capture_current(raw[0]).unwrap().is_none());
                panic!("unwind inner input");
            }))
            .is_err());
            capture_current(raw[0]).unwrap().unwrap()
        });
        assert!(capture_current(raw[0]).unwrap().is_none());
        assert_eq!(first, source.capture(&bytes, raw[0]).unwrap());
        let last = source.capture(&bytes, raw[1]).unwrap();
        assert_ne!(first, last);
        // A live generation must not follow the path to its replacement.
        fs::rename(&path, dir.path().join("old")).unwrap();
        fs::write(path, b"[]").unwrap();
        assert_eq!(last.read().unwrap(), br#""omega""#);
        assert_eq!(first.read().unwrap(), br#""alpha""#);
    }

    #[test]
    fn oversized_generation_is_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("store.json");
        File::create(&path)
            .unwrap()
            .set_len(MAX_SURFACE_STORE_BYTES as u64 + 1)
            .unwrap();
        assert_eq!(
            DiskSource::open(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn in_place_edits_are_denied_or_detected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("store.json");
        fs::write(&path, b"true").unwrap();
        let (source, bytes) = DiskSource::open(&path).unwrap();
        let data = source
            .capture(&bytes, serde_json::from_slice(&bytes).unwrap())
            .unwrap();
        #[cfg(windows)]
        {
            assert!(OpenOptions::new().write(true).open(path).is_err());
            assert_eq!(data.read().unwrap(), b"true");
        }
        #[cfg(not(windows))]
        {
            fs::write(path, b"null").unwrap();
            assert_eq!(data.read().unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
    }
}
