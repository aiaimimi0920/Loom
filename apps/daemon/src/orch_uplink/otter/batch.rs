//! A batch holds a checked cache path, never a second copy of the executable.
//! Download work does not hold the registry, uplink, or device relay locks.
use super::{client, compute, err, package, state, Grant, Owner, UplinkResult, BUSY, PLATFORM};
use crate::asset_library::DownloadEngineState;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

const CACHE: &str = "orch_cache_unavailable";
const BACKOFF: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];
type ResultSlot = Result<Arc<package::Package>, &'static str>;

enum Phase {
    Waiting(Instant),
    Fetching(Arc<DownloadEngineState>),
    Done(ResultSlot),
}

struct Job {
    phase: Phase,
    retries: usize,
    pinned: Option<package::Manifest>,
}
type Key = (PathBuf, String);
type Jobs = BTreeMap<Key, Job>;
static JOBS: Mutex<Jobs> = Mutex::new(Jobs::new());

impl Job {
    fn finish(&mut self, result: ResultSlot, now: Instant) {
        self.phase = match (&result, BACKOFF.get(self.retries)) {
            (Err("orch_download_failed" | CACHE), Some(delay)) => {
                self.retries += 1;
                Phase::Waiting(now + *delay)
            }
            _ => Phase::Done(result),
        };
    }

    fn invalidate(&mut self, now: Instant) {
        if let Phase::Done(Ok(pkg)) = &self.phase {
            // Other devices may already have part of this exact artifact. Never
            // elect a new manifest or replenish retries on a cache read failure.
            self.pinned = Some(pkg.manifest.clone());
            self.finish(Err(CACHE), now);
        }
    }
}

pub(super) fn invalidate(root: &Path, grant: &Grant) {
    if let Ok(mut jobs) = JOBS.lock() {
        if let Some(job) = jobs.get_mut(&(root.into(), grant.batch.clone())) {
            job.invalidate(Instant::now());
        }
    }
}

pub(super) fn retain(root: &Path, owner: Option<&Owner>) {
    if let Ok(mut jobs) = JOBS.lock() {
        jobs.retain(|(r, b), job| {
            let keep =
                r != root || owner.is_some_and(|s| s.otter_compute.values().any(|g| &g.batch == b));
            if let Phase::Fetching(engine) = &job.phase {
                if !keep {
                    engine.control.store(1, Ordering::Release);
                }
            }
            keep
        });
    }
}

fn fetch(
    key: &Key,
    owner: &Owner,
    grant: &Grant,
    engine: Arc<DownloadEngineState>,
) -> UplinkResult<Arc<package::Package>> {
    let saved = grant.manifest.as_ref().filter(|_| !grant.refresh);
    let pkg = package::obtain(
        &key.0,
        PLATFORM,
        saved,
        grant.manifest.as_ref(),
        engine.clone(),
    )?;
    if grant.refresh {
        let _guard = client::UPLINK_LOCK.lock().map_err(|_| err(503, BUSY))?;
        if engine.control.load(Ordering::Acquire) != 0 {
            return Err(err(409, "orch_compute_inactive"));
        }
        let mut s = compute::current(&key.0)?;
        if !compute::matches(&s, owner) {
            return Err(err(409, "orch_compute_inactive"));
        }
        let mut changed = false;
        for g in s.otter_compute.values_mut().filter(|g| g.batch == key.1) {
            g.manifest = Some(pkg.manifest.clone());
            g.refresh = false;
            changed = true;
        }
        if !changed {
            return Err(err(409, "orch_compute_inactive"));
        }
        state::write_principal_state(&key.0, s)?;
    }
    Ok(Arc::new(pkg))
}

fn complete(
    jobs: &mut Jobs,
    key: &Key,
    engine: &Arc<DownloadEngineState>,
    result: ResultSlot,
    now: Instant,
) {
    let Some(job) = jobs.get_mut(key) else { return };
    if matches!(&job.phase, Phase::Fetching(current) if Arc::ptr_eq(current, engine)) {
        job.finish(result, now);
    }
}

// Only an authorized poll may start work. Backoff never sleeps under the relay
// lock, retains a download slot or launches a timer that could outlive a grant.
fn offer_at(
    jobs: &mut Jobs,
    key: &Key,
    grant: &Grant,
    now: Instant,
    launch: impl FnOnce(Grant, Arc<DownloadEngineState>) -> bool,
) -> Option<ResultSlot> {
    if let Some(job) = jobs.get(key) {
        match &job.phase {
            Phase::Done(result) => return Some(result.clone()),
            Phase::Waiting(until) if now >= *until => (),
            _ => return None,
        }
    }
    if jobs
        .values()
        .filter(|j| matches!(j.phase, Phase::Fetching(_)))
        .count()
        >= 4
    {
        return None;
    }
    let job = jobs.entry(key.clone()).or_insert(Job {
        phase: Phase::Waiting(now),
        retries: 0,
        pinned: None,
    });
    let mut request = grant.clone();
    if let Some(manifest) = &job.pinned {
        request.manifest = Some(manifest.clone());
        request.refresh = false;
    }
    let engine = Arc::new(DownloadEngineState::default());
    if !launch(request, engine.clone()) {
        job.phase = Phase::Done(Err(BUSY));
        return Some(Err(BUSY));
    }
    job.phase = Phase::Fetching(engine);
    None
}

pub(super) fn offer(root: &Path, owner: &Owner, grant: &Grant) -> UplinkResult<Option<ResultSlot>> {
    let key = (root.to_owned(), grant.batch.clone());
    let mut jobs = JOBS.lock().map_err(|_| err(503, BUSY))?;
    Ok(offer_at(
        &mut jobs,
        &key,
        grant,
        Instant::now(),
        |request, engine| {
            let (worker_key, owner) = (key.clone(), owner.clone());
            thread::Builder::new()
                .name("loom-otter-package".into())
                .spawn(move || {
                    let result =
                        fetch(&worker_key, &owner, &request, engine.clone()).map_err(|e| e.code);
                    if let Ok(mut jobs) = JOBS.lock() {
                        complete(&mut jobs, &worker_key, &engine, result, Instant::now());
                    }
                })
                .is_ok()
        },
    ))
}

pub(super) fn chunk(pkg: &package::Package, offset: u64) -> UplinkResult<Value> {
    const BLOCK: u64 = 384 * 1024;
    let m = &pkg.manifest;
    if offset >= m.size || !offset.is_multiple_of(BLOCK) {
        return Err(err(400, "orch_otter_offset_invalid"));
    }
    let bad = || err(500, CACHE);
    let valid = |meta: &std::fs::Metadata| {
        meta.is_file() && !loom_security::metadata_has_link_semantics(meta) && meta.len() == m.size
    };
    if !valid(&pkg.path.symlink_metadata().map_err(|_| bad())?) {
        return Err(bad());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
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
    let mut file = options.open(&pkg.path).map_err(|_| bad())?;
    if !valid(&file.metadata().map_err(|_| bad())?) {
        return Err(bad());
    }
    let mut bytes = vec![0u8; (m.size - offset).min(BLOCK) as usize];
    file.seek(SeekFrom::Start(offset)).map_err(|_| bad())?;
    file.read_exact(&mut bytes).map_err(|_| bad())?;
    Ok(json!({"offset":offset,"data":STANDARD.encode(bytes)}))
}
