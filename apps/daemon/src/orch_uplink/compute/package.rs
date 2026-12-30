//! Only Loom contacts the publisher. A cached artifact is a signed manifest plus raw bytes.
use super::{err, source::Source, UplinkResult};
use crate::asset_library::{
    cleanup_download_engine_dir, start_engine_download, DownloadEngineState,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub(super) const PROTOCOL: &str = "orch.loom-node.v1";
const INVALID: &str = "orch_package_invalid";
const CACHE: &str = "orch_cache_unavailable";
const NETWORK: &str = "orch_download_failed";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    protocol: String,
    pub(in crate::orch_uplink) platform: String,
    pub(in crate::orch_uplink) version: String,
    pub(in crate::orch_uplink) size: u64,
    pub(in crate::orch_uplink) sha256: String,
    signature: String,
}

pub(in crate::orch_uplink) struct Package {
    pub manifest: Manifest,
    pub path: PathBuf,
    pub hit: bool,
}

pub(super) fn platform() -> String {
    format!("{}-{}", env::consts::OS, env::consts::ARCH)
}

pub(in crate::orch_uplink) fn configured() -> bool {
    pinned_key().is_ok() && Source::configured().is_ok()
}

pub(super) fn check_platform(p: &str) -> UplinkResult<()> {
    match p.split_once('-') {
        Some(("windows" | "linux" | "macos", "x86_64" | "aarch64")) => Ok(()),
        _ => Err(err(400, "orch_platform_invalid")),
    }
}

fn pinned_key() -> UplinkResult<VerifyingKey> {
    let bad = || err(503, "orch_package_key_missing");
    let raw = env::var("LOOM_ORCH_PACKAGE_KEY").map_err(|_| bad())?;
    let bytes = STANDARD
        .decode(raw)
        .map_err(|_| bad())?
        .try_into()
        .map_err(|_| bad())?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| bad())
}

impl Manifest {
    fn verify(&self, p: &str, key: &VerifyingKey) -> UplinkResult<Version> {
        let bad = || err(422, INVALID);
        let v = Version::parse(&self.version).map_err(|_| bad())?;
        if self.protocol != PROTOCOL
            || self.platform != p
            || self.size == 0
            || self.size > 64 * 1024 * 1024
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || !v.pre.is_empty()
            || !v.build.is_empty()
            || v.major.max(v.minor).max(v.patch) >= 1_000_000_000
        {
            return Err(bad());
        }
        let message = json!([PROTOCOL, p, self.version, self.size, self.sha256]).to_string();
        let bytes = STANDARD.decode(&self.signature).map_err(|_| bad())?;
        key.verify_strict(
            message.as_bytes(),
            &Signature::from_slice(&bytes).map_err(|_| bad())?,
        )
        .map_err(|_| err(422, "orch_package_signature_invalid"))?;
        Ok(v)
    }

    pub(super) fn verify_file(&self, path: &Path) -> UplinkResult<()> {
        let bad = || err(422, "orch_package_digest_invalid");
        let meta = path.symlink_metadata().map_err(|_| bad())?;
        if !meta.is_file()
            || loom_security::metadata_has_link_semantics(&meta)
            || meta.len() != self.size
        {
            return Err(bad());
        }
        let mut file = fs::File::open(path).map_err(|_| bad())?.take(self.size + 1);
        let mut hash = Sha256::new();
        if io::copy(&mut file, &mut hash).map_err(|_| bad())? != self.size
            || format!("{:x}", hash.finalize()) != self.sha256
        {
            return Err(bad());
        }
        Ok(())
    }
}

pub(super) fn private_dir(path: &Path) -> UplinkResult<()> {
    if let Err(e) = fs::create_dir(path) {
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(err(500, CACHE));
        }
    }
    let meta = path.symlink_metadata().map_err(|_| err(500, CACHE))?;
    if !meta.is_dir() || loom_security::metadata_has_link_semantics(&meta) {
        return Err(err(500, CACHE));
    }
    crate::restrict_sensitive_path_permissions(path, true).map_err(|_| err(500, CACHE))
}

pub(super) fn read_small(path: &Path) -> UplinkResult<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Ok(m)
            if m.is_file()
                && !loom_security::metadata_has_link_semantics(&m)
                && m.len() <= 16384 =>
        {
            fs::read(path).map(Some).map_err(|_| err(500, CACHE))
        }
        _ => Err(err(500, CACHE)),
    }
}

fn download(
    source: &Source,
    dir: &Path,
    path: &Path,
    m: &Manifest,
    engine: Arc<DownloadEngineState>,
) -> UplinkResult<()> {
    if fs::read_dir(dir)
        .map_err(|_| err(500, CACHE))?
        .take(65)
        .count()
        >= 64
    {
        return Err(err(409, "orch_cache_full"));
    }
    let stage = dir.join(uuid::Uuid::new_v4().simple().to_string());
    fs::create_dir(&stage).map_err(|_| err(500, CACHE))?;
    let result = (|| {
        let url = format!("{}/orch-packages/{}.bin", source.base, m.sha256);
        let (_relay, task, _) = start_engine_download(
            source.client()?,
            url,
            stage.clone(),
            m.size,
            Duration::from_secs(90),
            engine,
        )
        .map_err(|_| err(503, NETWORK))?;
        task.wait_timeout(Duration::from_secs(100))
            .map_err(|_| err(503, NETWORK))?;
        let file = stage.join("payload.zip"); // engine's internal name, not an archive
        m.verify_file(&file)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o700))
                .map_err(|_| err(500, CACHE))?;
        }
        fs::rename(file, path).map_err(|_| err(500, CACHE))
    })();
    cleanup_download_engine_dir(&stage);
    result
}

fn fetch(source: &Source, p: &str) -> UplinkResult<Manifest> {
    let response = source
        .client()?
        .get(format!("{}/orch-packages/{p}.json", source.base))
        .send()
        .map_err(|_| err(503, NETWORK))?;
    if response.status().as_u16() != 200 {
        return Err(err(503, NETWORK));
    }
    let mut bytes = Vec::new();
    response
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| err(503, NETWORK))?;
    if bytes.len() > 4096 {
        return Err(err(422, INVALID));
    }
    serde_json::from_slice(&bytes).map_err(|_| err(422, INVALID))
}

pub(in crate::orch_uplink) fn obtain(
    root: &Path,
    p: &str,
    saved: Option<&Manifest>,
    active: Option<&Manifest>,
    engine: Arc<DownloadEngineState>,
) -> UplinkResult<Package> {
    // One cache writer for local preparation, upgrades and all LAN batches.
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITER.lock().map_err(|_| err(503, CACHE))?;
    if engine.control.load(std::sync::atomic::Ordering::Acquire) != 0 {
        return Err(err(409, "orch_compute_inactive"));
    }
    check_platform(p)?;
    let key = pinned_key()?;
    let dir = root.join("orch-compute");
    private_dir(&dir)?;
    let index = dir.join(format!("{p}.json"));
    let source = Source::configured()?;
    let manifest = match saved {
        Some(m) => m.clone(),
        None => fetch(&source, p)?,
    };
    let version = manifest.verify(p, &key)?;
    if let Some(current) = active.filter(|m| m.platform == p) {
        let floor = current.verify(p, &key)?;
        if version < floor || (version == floor && current.sha256 != manifest.sha256) {
            return Err(err(409, "orch_package_rollback"));
        }
    }
    if let Some(bytes) = read_small(&index)? {
        let last: Manifest = serde_json::from_slice(&bytes).map_err(|_| err(500, CACHE))?;
        let previous = last.verify(p, &key)?;
        // Only the exact persisted last-good grant may be restored below the
        // download floor. Never lower that floor on recovery or restart.
        if (saved.is_none() && version < previous)
            || (version == previous && last.sha256 != manifest.sha256)
        {
            return Err(err(409, "orch_package_rollback"));
        }
    }
    let ext = if p.starts_with("windows-") {
        "exe"
    } else {
        "bin"
    };
    let path = dir.join(format!("{}.{ext}", manifest.sha256));
    let hit = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            download(&source, &dir, &path, &manifest, engine)?;
            false
        }
        _ => {
            manifest.verify_file(&path)?;
            true
        }
    };
    if saved.is_none() {
        crate::write_json_atomically(&index, &manifest).map_err(|_| err(500, CACHE))?;
    }
    Ok(Package {
        manifest,
        path,
        hit,
    })
}
