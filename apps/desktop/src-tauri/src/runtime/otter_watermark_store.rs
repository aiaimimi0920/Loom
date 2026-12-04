//! Same-user local Otter profile only. Pin directories while open; never follow
//! junctions or overwrite a competing baseline. Reads do not create a profile.
use super::{decode, encode, Mark, Snapshot};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    sync::atomic::{AtomicU64, Ordering},
};
const NAME: &str = "static-export-policy.json";
const NO_FOLLOW: u32 = 0x0020_0000;
const DIR: u32 = 0x0200_0000;
const REPARSE: u32 = 0x400;
pub(super) fn profile() -> Result<PathBuf, String> {
    std::env::var_os("OTTER_NATIVE_PROFILE_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|v| PathBuf::from(v).join("OtterNative")))
        .ok_or_else(|| "Missing local Otter profile directory".into())
}
fn pins(root: &Path, create: bool) -> io::Result<Option<Vec<File>>> {
    let invalid =
        || io::Error::other("Otter profile must use ordinary, non-reparse local directories");
    if !root.is_absolute()
        || root.file_name().is_none()
        || root.components().count() > 128
        || root
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        || !matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(disk) if disk.eq_ignore_ascii_case(&b'C')))
    {
        return Err(invalid());
    }
    let mut guards = Vec::new();
    let mut part = PathBuf::new();
    for c in root.components() {
        part.push(c);
        match c {
            Component::Prefix(_) => continue,
            Component::Normal(_) if create => match fs::create_dir(&part) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            },
            Component::RootDir | Component::Normal(_) => (),
            _ => return Err(invalid()),
        }
        let guard = match OpenOptions::new()
            .read(true)
            .share_mode(3)
            .custom_flags(DIR | NO_FOLLOW)
            .open(&part)
        {
            Err(e) if !create && e.kind() == io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let meta = guard.metadata()?;
        if !meta.is_dir() || meta.file_attributes() & REPARSE != 0 {
            return Err(invalid());
        }
        guards.push(guard);
    }
    Ok(Some(guards))
}
fn bytes(path: &Path) -> io::Result<Option<String>> {
    let f = match OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(NO_FOLLOW)
        .open(path)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let meta = f.metadata()?;
    if !meta.is_file() || meta.file_attributes() & REPARSE != 0 || meta.len() > 4096 {
        return Err(io::Error::other("Invalid local Otter watermark file"));
    }
    let mut content = String::new();
    f.take(4097).read_to_string(&mut content)?;
    if content.len() > 4096 {
        return Err(io::Error::other("Otter watermark file too large"));
    }
    Ok(Some(content))
}
pub(super) fn read(root: &Path) -> Result<Snapshot, String> {
    let guards = pins(root, false).map_err(|e| e.to_string())?;
    if guards.is_none() {
        return decode(None);
    }
    decode(bytes(&root.join(NAME)).map_err(|e| e.to_string())?)
}
pub(super) fn save(root: &Path, revision: Option<String>, mark: Mark) -> Result<Snapshot, String> {
    let next = encode(mark)?;
    let _pins = pins(root, true).map_err(|e| e.to_string())?;
    let path = root.join(NAME);
    // All Loom instances serialize with the same deny-share handle (released even
    // after a crash). Otter is a read-only consumer of this global preference.
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(NO_FOLLOW)
        .open(root.join(".loom-watermark.lock"))
        .map_err(|e| e.to_string())?;
    if lock
        .metadata()
        .map_err(|e| e.to_string())?
        .file_attributes()
        & REPARSE
        != 0
    {
        return Err("Invalid Otter policy lock".into());
    }
    let current = bytes(&path).map_err(|e| e.to_string())?;
    if current != revision {
        return Err("Otter watermark changed; reload before saving.".into());
    }
    decode(current.clone())?;
    static ID: AtomicU64 = AtomicU64::new(0);
    let temp = root.join(format!(
        ".loom-watermark-{}-{}.tmp",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut stage = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    let staged = stage
        .write_all(next.as_bytes())
        .and_then(|_| stage.sync_all());
    drop(stage);
    let publish = staged.and_then(|_| {
        if bytes(&path)? != revision {
            return Err(io::Error::other("Concurrent Otter policy update"));
        }
        if revision.is_some() {
            fs::rename(&temp, &path)
        } else {
            // First publication must fail rather than clobber an intervening creator.
            fs::hard_link(&temp, &path)
        }
    });
    // On replacement success the staged path no longer belongs to us.
    if publish.is_err() || revision.is_none() {
        match fs::remove_file(&temp) {
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => {
                return Err(format!(
                    "Otter policy staging cleanup failed: {e}; publication: {publish:?}"
                ))
            }
        }
    }
    publish.map_err(|e| e.to_string())?;
    decode(Some(next))
}

#[test]
fn watermark_native_profile_roundtrip_rejects_stale_and_invalid_updates() {
    for path in [
        r"Z:\cold\Otter",
        r"\\server\share\Otter",
        r"C:\",
        r"C:\foo\..\bar",
        r"\\?\C:\Otter",
        r"C:relative",
    ] {
        assert!(pins(Path::new(path), false).is_err(), "{path}");
        assert!(pins(Path::new(path), true).is_err(), "{path}");
    }
    // Hosted runners can check out on D:, but the profile contract is C:-only.
    let local_app_data = std::env::var_os("LOCALAPPDATA").expect("Windows LOCALAPPDATA");
    let root = PathBuf::from(local_app_data).join(format!(
        "loom-watermark-contract-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    assert!(!root.exists());
    assert!(!read(&root).unwrap().mark.enabled);
    assert!(!root.exists());
    let expected = include_str!("../../tests/fixtures/otter-watermark-enabled.json").trim_end();
    let mark = decode(Some(expected.into())).unwrap().mark;
    let saved = save(&root, None, mark.clone()).unwrap();
    assert_eq!(fs::read_to_string(root.join(NAME)).unwrap(), expected);
    assert_eq!(read(&root).unwrap().mark, mark);
    let mut invalid = mark.clone();
    invalid.pattern = "{unknown}".into();
    assert!(save(&root, saved.revision.clone(), invalid).is_err());
    assert!(save(&root, None, Mark::default()).is_err());
    assert_eq!(read(&root).unwrap().mark, mark);
    let disabled = save(
        &root,
        saved.revision,
        Mark {
            enabled: false,
            ..mark.clone()
        },
    )
    .unwrap();
    assert_eq!(
        disabled.mark,
        Mark {
            enabled: false,
            ..mark
        }
    );
    fs::write(root.join(NAME), b"corrupt").unwrap();
    assert!(read(&root).is_err());
    assert!(save(&root, Some("corrupt".into()), Mark::default()).is_err());
    assert_eq!(fs::read(root.join(NAME)).unwrap(), b"corrupt");
    fs::remove_file(root.join(NAME)).unwrap();
    fs::remove_file(root.join(".loom-watermark.lock")).unwrap();
    fs::remove_dir(root).unwrap();
}
