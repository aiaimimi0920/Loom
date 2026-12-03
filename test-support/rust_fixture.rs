// Included only by the two crates that build standalone executables for runtime tests.
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn regular_file(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !loom_security::metadata_has_link_semantics(&meta) => {
            Ok(true)
        }
        Ok(_) => Err(io::Error::other(
            "unexpected file type in Rust fixture cache",
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn digest(path: &Path) -> io::Result<String> {
    let mut sha = Sha256::new();
    io::copy(&mut File::open(path)?, &mut sha)?;
    Ok(format!("{:x}", sha.finalize()))
}

fn directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            let meta = fs::symlink_metadata(path)?;
            if meta.is_dir() && !loom_security::metadata_has_link_semantics(&meta) {
                Ok(())
            } else {
                Err(io::Error::other("unexpected Rust fixture cache directory"))
            }
        }
        Err(e) => Err(e),
    }
}

fn cached_binary(
    dir: &Path,
    build: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    directory(dir)?;
    let lock_path = dir.join("build.lock");
    regular_file(&lock_path)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)?;
    lock.lock()?; // Released by the OS even when nextest terminates a worker.
    let bin = dir.join(format!("fixture{}", std::env::consts::EXE_SUFFIX));
    let receipt = dir.join("sha256");
    let has_bin = regular_file(&bin)?;
    let has_receipt = regular_file(&receipt)?;
    if has_bin
        && has_receipt
        && fs::metadata(&receipt)?.len() == 64
        && fs::read_to_string(&receipt).is_ok_and(|s| Some(s) == digest(&bin).ok())
    {
        return Ok(bin);
    }
    let stage = tempfile::tempdir_in(dir)?;
    let staged_bin = stage.path().join(bin.file_name().unwrap());
    build(stage.path(), &staged_bin)?;
    let hash = digest(&staged_bin)?;
    fs::rename(staged_bin, &bin)?;
    fs::write(receipt, hash)?;
    Ok(bin)
}

pub(super) fn compile(source: &str, destination: &Path) {
    static COMPILER: OnceLock<(std::ffi::OsString, Vec<u8>)> = OnceLock::new();
    let (rustc, version) = COMPILER.get_or_init(|| {
        let command = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let version = Command::new(&command)
            .arg("-vV")
            .output()
            .expect("query rustc");
        assert!(version.status.success(), "rustc -vV failed");
        (command, version.stdout)
    });
    let mut sha = Sha256::new();
    for part in [
        b"host-fixture-v1:-Cdebuginfo=0".as_slice(),
        rustc.as_encoded_bytes(),
        version,
        source.as_bytes(),
    ] {
        sha.update(part);
        sha.update([0]);
    }
    // Same trust boundary as the test executable, never a predictable shared system-temp binary.
    let exe = std::env::current_exe().expect("locate test binary");
    let root = exe
        .parent()
        .expect("Cargo test output directory")
        .join("loom-rust-fixtures");
    directory(&root).expect("create fixture cache under test output");
    let bin = cached_binary(&root.join(format!("{:x}", sha.finalize())), |stage, bin| {
        let src = stage.join("fixture.rs");
        fs::write(&src, source)?;
        let status = Command::new(rustc)
            .arg(src)
            .args(["-C", "debuginfo=0", "-o"])
            .arg(bin)
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("rustc failed: {status}")))
        }
    })
    .expect("materialize compiled Rust fixture");
    fs::create_dir_all(destination.parent().expect("fixture destination"))
        .expect("create runtime directory");
    fs::copy(bin, destination).expect("copy compiled Rust fixture");
}

#[test]
fn cold_workers_build_once_and_a_corrupt_fixture_is_rebuilt() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let temp = tempfile::tempdir().unwrap();
    let key = temp.path().join("key");
    let builds = AtomicUsize::new(0);
    let get = || {
        cached_binary(&key, |_, file| {
            builds.fetch_add(1, Ordering::SeqCst);
            fs::write(file, b"compiled fixture")
        })
        .unwrap()
    };
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(&get);
        }
    });
    let bin = get();
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    fs::write(&bin, b"incomplete fixture").unwrap();
    assert_eq!(fs::read(get()).unwrap(), b"compiled fixture");
    assert_eq!(builds.load(Ordering::SeqCst), 2);
}
